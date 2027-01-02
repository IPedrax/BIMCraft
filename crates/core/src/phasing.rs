//! Phases and design options. A project has phases in order (Existing, Demolition, New Construction): each
//! element is made in one (its `Phase Created`, the first unless it says) and may be taken down in
//! a later one (`Phase Demolished`); a view has a phase, and a phase filter that says how each of
//! the four things an element can be in that phase (new, existing, demolished, temporary: made and
//! taken down within it) shows: as its category does, as the project's overrides for it say, or not
//! at all. A project may also have sets of design options: an element in one option of a set shows
//! only in a view that shows that option (a view's own choice, else the set's primary). Both are
//! values elements hold among their parameters, under names no project parameter may take, so
//! copies, `modify`, schedules and view filters reach them as they reach any other.

use bimcraft_i18n::msg;

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::graphics::{Dash, Graphics, Override, Style};
use crate::ids::Guid;
use crate::language::Language;
use crate::model::{Element, Id, MAX_TEXT, Model};

/// The parameters an element holds its phase and its design option in.
pub const CREATED: &str = "Phase Created";
pub const DEMOLISHED: &str = "Phase Demolished";
pub const OPTION: &str = "Design Option";

pub const MAX_PHASES: usize = 64;
pub const MAX_PHASE_FILTERS: usize = 64;
pub const MAX_OPTION_SETS: usize = 32;
pub const MAX_OPTIONS: usize = 16;

/// Whether `name` is one of the parameters phases and design options live in.
pub fn reserved(name: &str) -> bool {
    matches!(name, CREATED | DEMOLISHED | OPTION)
}

/// What an element is in a view's phase.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    /// Made in it, and still standing at its end.
    New,
    /// Made before it, and still standing at its end.
    Existing,
    /// Made before it, and taken down in it.
    Demolished,
    /// Made and taken down in it.
    Temporary,
}

impl Status {
    pub const ALL: [Status; 4] = [Status::New, Status::Existing, Status::Demolished, Status::Temporary];

    pub fn name(self) -> &'static str {
        match self {
            Status::New => "new",
            Status::Existing => "existing",
            Status::Demolished => "demolished",
            Status::Temporary => "temporary",
        }
    }
}

/// How a phase filter shows what is in a status.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Presentation {
    /// As its category's overrides, and the view's, say.
    #[default]
    ByCategory,
    /// As the project's overrides for the status say.
    Overridden,
    NotDisplayed,
}

/// A phase filter: how each status shows.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PhaseFilter {
    pub new: Presentation,
    pub existing: Presentation,
    pub demolished: Presentation,
    pub temporary: Presentation,
}

impl PhaseFilter {
    pub fn of(&self, status: Status) -> Presentation {
        match status {
            Status::New => self.new,
            Status::Existing => self.existing,
            Status::Demolished => self.demolished,
            Status::Temporary => self.temporary,
        }
    }

    pub fn set(&mut self, status: Status, p: Presentation) {
        match status {
            Status::New => self.new = p,
            Status::Existing => self.existing = p,
            Status::Demolished => self.demolished = p,
            Status::Temporary => self.temporary = p,
        }
    }
}

/// A set of design options: the options, and which is the primary, the one a view shows unless it
/// chooses.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OptionSet {
    pub options: Vec<String>,
    pub primary: String,
}

/// A new project's phases to start from, in `language`: what stands, what comes down, and
/// what is built, so a renovation needs no phase added before demolition can be marked.
pub fn phases(language: Language) -> Vec<String> {
    [msg!("Existing"), msg!("Demolition"), msg!("New Construction")].map(|w| language.word(w).to_string()).to_vec()
}

/// The phases a file that leaves them out has: the two a project started with before
/// Demolition joined them. Only the file format's default, never a new project's seed, so
/// an existing project opens with the phases it was saved with, none inserted.
pub fn default_phases() -> Vec<String> {
    [msg!("Existing"), msg!("New Construction")].map(|w| Language::English.word(w).to_string()).to_vec()
}

/// The comparative: what stands, what comes down and what is built in one view, each status drawn as the phases' overrides
/// say. A project starts with no filter for it; a renovation view makes one named [`COMPARATIVE`], in the project's language,
/// the first time it shows it.
pub const COMPARATIVE_FILTER: PhaseFilter = PhaseFilter {
    new: Presentation::Overridden,
    existing: Presentation::Overridden,
    demolished: Presentation::Overridden,
    temporary: Presentation::Overridden,
};
pub const COMPARATIVE: &str = msg!("Comparative");

/// The phase filters a project starts with, in `language`.
pub fn filters(language: Language) -> BTreeMap<String, PhaseFilter> {
    use Presentation::{ByCategory as B, NotDisplayed as N, Overridden as O};
    let f = |new, existing, demolished, temporary| PhaseFilter { new, existing, demolished, temporary };
    [
        (msg!("Show All"), f(B, B, B, B)),
        (msg!("Show Complete"), f(B, B, N, B)),
        (msg!("Show New"), f(B, N, N, N)),
        (msg!("Show Previous + Demolished"), f(N, B, O, N)),
        (msg!("Show Previous + New"), f(B, O, N, B)),
    ]
    .into_iter()
    .map(|(n, f)| (language.word(n).to_string(), f))
    .collect()
}

pub fn default_filters() -> BTreeMap<String, PhaseFilter> {
    filters(Language::English)
}

/// What each status is drawn as when a phase filter says so, in a new project: what stood
/// before in halftone, what comes down dashed and red, and what is built solid red, as a
/// renovation's comparative drawing has them.
pub fn overrides() -> BTreeMap<Status, Override> {
    let red = Some([200, 40, 30]);
    let dashed = Style { color: red, dash: Some(Dash::Dashed), ..Style::default() };
    let solid = Style { color: red, ..Style::default() };
    [
        (Status::New, Override { projection: solid.clone(), cut: solid, ..Override::default() }),
        (Status::Existing, Override { halftone: true, ..Override::default() }),
        (Status::Demolished, Override { projection: dashed.clone(), cut: dashed, ..Override::default() }),
    ]
    .into_iter()
    .collect()
}

/// The overrides a file that leaves them out has: existing halftone and demolished dashed
/// red, as a project started with before new work had an override of its own. Only the
/// file format's default, never a new project's seed, so an existing project opens drawn
/// as it was saved until its designer gives new work an override.
pub fn default_overrides() -> BTreeMap<Status, Override> {
    let red = Some([200, 40, 30]);
    let dashed = Style { color: red, dash: Some(Dash::Dashed), ..Style::default() };
    [
        (Status::Existing, Override { halftone: true, ..Override::default() }),
        (Status::Demolished, Override { projection: dashed.clone(), cut: dashed, ..Override::default() }),
    ]
    .into_iter()
    .collect()
}

/// Whether a project's phases, phase filters and overrides are the ones a new English project has:
/// then its file leaves them out.
pub fn is_default_phases(p: &Vec<String>) -> bool {
    *p == default_phases()
}

pub fn is_default_filters(f: &BTreeMap<String, PhaseFilter>) -> bool {
    *f == default_filters()
}

/// Whether `o` is what a file that leaves the overrides out is read with ([`default_overrides`]): then a project file does. A new
/// project's three are not, and are written.
pub fn is_file_default_overrides(o: &BTreeMap<Status, Override>) -> bool {
    *o == default_overrides()
}

/// Whether `o` is what a new project starts with, as a project read from IFC does: then an IFC file leaves them out.
pub fn is_default_overrides(o: &BTreeMap<Status, Override>) -> bool {
    *o == overrides()
}

/// Whether `o` is what a new project starts with ([`overrides`]): IFC leaves
/// those out, as a project read from IFC starts with them, and writes any
/// other set — the older pair included — as the project's own.
pub fn is_new_project_overrides(o: &BTreeMap<Status, Override>) -> bool {
    *o == overrides()
}

/// Where phase `name` stands in the project's order.
pub fn index(m: &Model, name: &str) -> Option<usize> {
    m.phases.iter().position(|p| p == name)
}

/// A built-in parameter an element holds itself, or inherits. Doors and windows follow their wall,
/// parts their layer or host.
pub fn value<'a>(m: &'a Model, e: &'a Element, key: &str) -> Option<&'a str> {
    let own = e.params().and_then(|p| p.get(key)).and_then(Value::as_str);
    own.or_else(|| match e {
        Element::Door(o) | Element::Window(o) => m.wall(o.host)?.params.get(key)?.as_str(),
        Element::Part(p) => m.part_inherited_value(p, key),
        _ => None,
    })
}

/// What element `e` is in the phase at `at` in the project's order; none when it isn't there: made
/// after it, or taken down before it. Only what holds parameters is phased: annotation is a view's.
pub fn status(m: &Model, e: &Element, at: usize) -> Option<Status> {
    e.params()?;
    let created = value(m, e, CREATED).and_then(|n| index(m, n)).unwrap_or(0);
    let demolished = value(m, e, DEMOLISHED).and_then(|n| index(m, n));
    status_at(created, demolished, at)
}

/// What is made in the phase at `created` and taken down in the one at `demolished` is in the phase at `at`.
/// Whether `e` stands in the phase at `at`: a status there. A room separator
/// carries its phase like any other element — drawn for the new construction
/// it divides that phase alone, and the existing yard it was drawn over stays
/// one room there; one with no phase written was made in the first phase and
/// never taken down, as an older file reads, standing in every phase.
pub fn standing(m: &Model, e: &Element, at: usize) -> bool {
    status(m, e, at).is_some()
}

pub fn status_at(created: usize, demolished: Option<usize>, at: usize) -> Option<Status> {
    if created > at {
        return None;
    }
    match demolished {
        Some(d) if d < at => None,
        Some(d) if d == at => Some(if created == at { Status::Temporary } else { Status::Demolished }),
        _ => Some(if created == at { Status::New } else { Status::Existing }),
    }
}

/// The two phases a renovation's statuses are read in: the one before `new` (what stands) and `new` (the work), by their
/// places in the project's order. Refused in a project of one phase, and for the first phase, which nothing stands before.
pub fn renovation_phases(m: &Model, new: Option<&str>) -> Result<(usize, usize), String> {
    if m.phases.len() < 2 {
        let only = m.phases.first().map(String::as_str).unwrap_or_default();
        return Err(format!(
            "the project has one phase, `{only}`: renovation needs one for what stands and a later one for the work; add one with `phase {{name}}`"
        ));
    }
    let at = match new {
        None => m.phases.len() - 1,
        Some(n) => index(m, n).ok_or_else(|| format!("no phase `{n}` (there are: {})", m.phases.join(", ")))?,
    };
    if at == 0 {
        return Err(format!(
            "`{}` is the first phase: nothing stands before it to be existing or demolished; give a later one",
            m.phases.first().map(String::as_str).unwrap_or_default()
        ));
    }
    // A Demolition phase standing just before the work is where things come down, and what
    // stands is the phase before that; without one, what stands is the phase before the work
    // and things come down in the work itself, as projects of two phases have always read.
    let existing = if at >= 2 && m.phases[at - 1] == m.language.word(msg!("Demolition")) { at - 2 } else { at - 1 };
    Ok((existing, at))
}

/// Where what is demolished comes down, for work in phase `at` with what stands in
/// `existing`: the Demolition phase between them when there is one, else the work itself.
fn demolished_at(m: &Model, existing: usize, at: usize) -> usize {
    if existing + 2 == at && m.phases[at - 1] == m.language.word(msg!("Demolition")) { at - 1 } else { at }
}

/// The phase what is drawn in `status` is made in and the one it is taken down in, a session's `phase` and `demolish`, with
/// `new` the work's phase (the project's last unless it says) and the one before it what stands: existing is made in that
/// one, to be demolished is made there and taken down in the work, new is made in the work. Refused as
/// [`renovation_phases`] refuses.
pub fn drawn_in(m: &Model, status: Status, new: Option<&str>) -> Result<(Option<String>, Option<String>), String> {
    let (existing, at) = renovation_phases(m, new)?;
    let name = |i: usize| m.phases.get(i).cloned();
    Ok(match status {
        Status::New => (name(at), None),
        Status::Demolished => (name(existing), name(demolished_at(m, existing, at))),
        Status::Existing | Status::Temporary => (name(existing), None),
    })
}

/// Gives element `id` the status `status` (new, existing or demolished) in the phase at `at`, the one before it being
/// what stands: new is made in it; existing and demolished stand from before it (the phase they were made in, if that
/// is before, else the one before), and are taken down in it or not. A door, a window or a part is given a phase of its own,
/// so it no longer follows its host. Refused for an element that holds no phase, or the temporary status.
pub fn give_status(m: &mut Model, id: Id, status: Status, at: usize) -> Result<(), String> {
    give_status_down(m, id, status, at, None)
}

/// [`give_status`], with what is demolished coming down in phase `down` itself, as closing a
/// shaft in a chosen phase asks, rather than in a Demolition phase before the work.
pub fn give_status_down(m: &mut Model, id: Id, status: Status, at: usize, down: Option<usize>) -> Result<(), String> {
    let Some(e) = m.elements.get(id) else { return Err(format!("no element {id}")) };
    if e.params().is_none() {
        return Err(format!("{id} ({}) holds no phase: it belongs to a view or to the whole project", e.category()));
    }
    let follows = matches!(e, Element::Door(_) | Element::Window(_) | Element::Part(_));
    let made = value(m, e, CREATED).and_then(|n| index(m, n)).unwrap_or(0);
    let existing = if at >= 2 && m.phases[at - 1] == m.language.word(msg!("Demolition")) { at - 2 } else { at - 1 };
    let created = match status {
        Status::New => at,
        Status::Existing | Status::Demolished => made.min(existing),
        Status::Temporary => return Err("temporary isn't a status to give: say new, existing or demolished".into()),
    };
    let down = down.unwrap_or_else(|| demolished_at(m, existing, at));
    let (Some(created), Some(demolished)) = (m.phases.get(created).cloned(), m.phases.get(down).cloned()) else {
        return Err(format!("no phase at {at} (there are: {})", m.phases.join(", ")));
    };
    let first = m.phases.first() == Some(&created);
    let Some(params) = m.elements.get_mut(id).and_then(Element::params_mut) else { return Ok(()) };
    if first && !follows {
        params.remove(CREATED);
    } else {
        params.insert(CREATED.into(), Value::String(created));
    }
    if status == Status::Demolished {
        params.insert(DEMOLISHED.into(), Value::String(demolished));
    } else {
        params.remove(DEMOLISHED);
    }
    Ok(())
}

/// Whether elements `a` and `b` ever stand together: neither is taken down before the other is made, and they aren't in two
/// options of one set. What is made and taken down in one phase stands through it.
pub(crate) fn stand_together(m: &Model, a: &Element, b: &Element) -> bool {
    let life = |e: &Element| {
        let created = value(m, e, CREATED).and_then(|n| index(m, n)).unwrap_or(0);
        let demolished = value(m, e, DEMOLISHED).and_then(|n| index(m, n));
        (created, demolished.map_or(usize::MAX, |d| d.max(created + 1)))
    };
    let ((made, down), (other_made, other_down)) = (life(a), life(b));
    let option = |e| value(m, e, OPTION).and_then(|v| v.split_once(": "));
    let apart = matches!((option(a), option(b)), (Some((set, x)), Some((other, y))) if set == other && x != y);
    made < other_down && other_made < down && !apart
}

/// Whether anything in `m` is phased or in a design option.
pub fn any(m: &Model) -> bool {
    match m.derived.made(&m.elements) {
        Some(look) => look.any_phased(),
        None => m.elements.values().any(|e| e.params().is_some_and(|p| p.keys().any(|k| reserved(k)))),
    }
}

/// Whether element `id` stood before the phase at `at` in the project's order and is taken down in it.
pub(crate) fn taken_down_in(m: &Model, id: Id, at: usize) -> bool {
    m.elements.get(id).is_some_and(|e| status(m, e, at) == Some(Status::Demolished))
}

/// Whether a view that shows the options `g` chooses shows element `e`: one in no option shows
/// everywhere; one in an option, where its set's chosen option, else its primary, is that one.
pub fn option_shown(m: &Model, g: &Graphics, e: &Element) -> bool {
    let Some((set, option)) = value(m, e, OPTION).and_then(|v| v.split_once(": ")) else { return true };
    let Some(s) = m.option_sets.get(set) else { return true };
    g.options.get(set).unwrap_or(&s.primary) == option
}

/// What a project's names of phases, phase filters and option sets and their options must be.
fn named(who: &str, n: &str) -> Result<(), String> {
    if n.trim().is_empty() || n.trim() != n || n.chars().count() > MAX_TEXT {
        return Err(format!(
            "{who} `{n}`: a name is 1 to {MAX_TEXT} characters, with nothing before or after it but letters, digits and the like"
        ));
    }
    Ok(())
}

/// Whether the project's phases, phase filters, overrides and option sets are sound.
pub(crate) fn check_project(m: &Model) -> Result<(), String> {
    if m.phases.is_empty() || m.phases.len() > MAX_PHASES {
        return Err(format!("a project has 1 to {MAX_PHASES} phases, not {}", m.phases.len()));
    }
    let mut seen = BTreeSet::new();
    for p in &m.phases {
        named("phase", p)?;
        if !seen.insert(p.as_str()) {
            return Err(format!("phase `{p}` is in the project twice"));
        }
    }
    if m.phase_filters.len() > MAX_PHASE_FILTERS {
        return Err(format!("the project has {} phase filters; it holds up to {MAX_PHASE_FILTERS}", m.phase_filters.len()));
    }
    for n in m.phase_filters.keys() {
        named("phase filter", n)?;
    }
    for (s, o) in &m.phase_overrides {
        o.check(&format!("the {} phase's overrides", s.name()))?;
        o.check_patterns(m)?;
        if o.hidden || o.transparency > 0 {
            return Err(format!("the {} phase's overrides: a phase filter hides what it doesn't display; overrides draw", s.name()));
        }
    }
    if m.option_sets.len() > MAX_OPTION_SETS {
        return Err(format!("the project has {} option sets; it holds up to {MAX_OPTION_SETS}", m.option_sets.len()));
    }
    for (n, s) in &m.option_sets {
        named("design option set", n)?;
        if n.contains(':') {
            return Err(format!("design option set `{n}`: a name has no colon in it"));
        }
        if s.options.is_empty() || s.options.len() > MAX_OPTIONS {
            return Err(format!("design option set `{n}` has 1 to {MAX_OPTIONS} options, not {}", s.options.len()));
        }
        let mut seen = BTreeSet::new();
        for o in &s.options {
            named(&format!("design option set `{n}`: option"), o)?;
            if o.contains(':') {
                return Err(format!("design option set `{n}`: option `{o}`: a name has no colon in it"));
            }
            if !seen.insert(o.as_str()) {
                return Err(format!("design option set `{n}` has option `{o}` twice"));
            }
        }
        if !s.options.contains(&s.primary) {
            return Err(format!("design option set `{n}`: its primary `{}` isn't one of its options", s.primary));
        }
    }
    Ok(())
}

/// Whether the project has design option `value` (`set: option`).
pub fn option_exists(m: &Model, value: &str) -> bool {
    value.split_once(": ").is_some_and(|(s, o)| m.option_sets.get(s).is_some_and(|set| set.options.iter().any(|x| x == o)))
}

/// Whether `v`, the value of built-in parameter `key`, is one the project has; none for another key.
pub(crate) fn check_value(m: &Model, who: &str, key: &str, v: &Value) -> Option<Result<(), String>> {
    let text = v.as_str();
    Some(match key {
        CREATED | DEMOLISHED => match text {
            Some(n) if index(m, n).is_some() => Ok(()),
            _ => Err(format!("{who}: `{key}` is one of the project's phases ({}), not {v}", m.phases.join(", "))),
        },
        OPTION => match text.and_then(|t| t.split_once(": ")) {
            Some((s, o)) if m.option_sets.get(s).is_some_and(|set| set.options.iter().any(|x| x == o)) => Ok(()),
            _ => Err(format!("{who}: `{key}` is `set: option`, one the project has, not {v}")),
        },
        _ => return None,
    })
}

/// Whether the elements' phases are in order: nothing taken down before it was made.
pub(crate) fn check_order(m: &Model, who: &str, e: &Element) -> Result<(), String> {
    let created = value(m, e, CREATED).and_then(|n| index(m, n)).unwrap_or(0);
    if let Some(d) = value(m, e, DEMOLISHED).and_then(|n| index(m, n))
        && d < created
    {
        return Err(format!("{who}: it can't be demolished in a phase before the one it was made in"));
    }
    Ok(())
}

/// Every element holding built-in parameter `key` with value `value`.
pub(crate) fn holders(m: &Model, key: &str, value: &str) -> Vec<Id> {
    m.elements
        .iter()
        .filter(|(_, e)| e.params().and_then(|p| p.get(key)).and_then(Value::as_str) == Some(value))
        .map(|(id, _)| *id)
        .collect()
}

/// What holds built-in parameter `key` with value `old` holds `new`: the elements, and group types' members, so a group stays as
/// its type has it.
fn set_held(m: &mut Model, key: &str, old: &str, new: &str) {
    for id in holders(m, key, old) {
        if let Some(params) = m.elements.get_mut(id).and_then(Element::params_mut) {
            params.insert(key.into(), Value::String(new.into()));
        }
    }
    for params in crate::groups::member_elements_mut(m).filter_map(Element::params_mut) {
        if params.get(key).and_then(Value::as_str) == Some(old) {
            params.insert(key.into(), Value::String(new.into()));
        }
    }
}

/// Name the first phase in what was made in it, which holds no value: before another comes first, or it goes.
pub(crate) fn pin_first(m: &mut Model) {
    let Some(first) = m.phases.first().cloned() else { return };
    // A door or window follows its wall, and a part what it is a part of, which are named here too.
    let loose: Vec<Id> = m
        .elements
        .iter()
        .filter(|(_, e)| {
            let follows = matches!(e, Element::Door(_) | Element::Window(_) | Element::Part(_));
            !follows && e.params().is_some() && value(m, e, CREATED).is_none()
        })
        .map(|(id, _)| *id)
        .collect();
    for id in loose {
        if let Some(params) = m.elements.get_mut(id).and_then(Element::params_mut) {
            params.insert(CREATED.into(), Value::String(first.clone()));
        }
    }
    // Group types' members as their elements.
    for e in crate::groups::member_elements_mut(m).filter(|e| !matches!(e, Element::Door(_) | Element::Window(_))) {
        if let Some(params) = e.params_mut() {
            params.entry(CREATED.into()).or_insert_with(|| Value::String(first.clone()));
        }
    }
}

/// Whether anything holds phase `name`: an element made or taken down in it (the first phase holds what has no value),
/// a view or a template showing it, or the session.
pub(crate) fn holds_phase(m: &Model, session: Option<&str>, name: &str) -> bool {
    session == Some(name)
        || !holders(m, CREATED, name).is_empty()
        || !holders(m, DEMOLISHED, name).is_empty()
        || (m.phases.first().map(String::as_str) == Some(name)
            && m.elements.values().any(|e| e.params().is_some() && value(m, e, CREATED).is_none()))
        || m.composed_elements().into_iter().filter_map(|id| m.elements.get(id)).any(|e| compositions(e).iter().any(|(p, _)| *p == name))
        || m.elements.values().any(|e| crate::room_outline::outlines_of(e).is_some_and(|o| o.iter().any(|s| s.phase == name)))
        || m.elements.values().any(|e| crate::graphics::graphics_of_element(e).is_some_and(|g| g.phase.as_deref() == Some(name)))
        || m.view_templates.values().any(|t| t.graphics.phase.as_deref() == Some(name))
}

/// Each schedule of the project, to follow a phase or a design option that changes name or goes.
fn schedules(m: &mut Model) -> impl Iterator<Item = &mut crate::model::Schedule> {
    m.elements.values_mut().filter_map(|e| if let Element::Schedule(sc) = e { Some(sc) } else { None })
}

/// The phases element `e` has a composition of its own in (a floor's, a wall's, a ceiling's, a column's or a beam's), in the order it keeps them,
/// each with whether that one demolishes a layer. None for an element as its type has it.
pub(crate) fn compositions(e: &Element) -> Vec<(&str, bool)> {
    fn of<'a>(phase: &'a str, layers: &[crate::model::Layer]) -> (&'a str, bool) {
        (phase, layers.iter().any(|l| l.demolished))
    }
    fn member(all: &[crate::model::MemberComposition]) -> Vec<(&str, bool)> {
        all.iter().map(|c| (c.phase.as_str(), c.sides.iter().flat_map(|s| &s.layers).any(|l| l.demolished))).collect()
    }
    match e {
        Element::Floor(f) => f.compositions.iter().map(|c| of(&c.phase, &c.layers)).collect(),
        Element::Wall(w) => w.compositions.iter().map(|c| of(&c.phase, &c.layers)).collect(),
        Element::Ceiling(c) => c.compositions.iter().map(|c| of(&c.phase, &c.layers)).collect(),
        Element::StructuralColumn(c) => member(&c.compositions),
        Element::Beam(r) => member(&r.compositions),
        _ => Vec::new(),
    }
}

/// What was made, taken down and shown in phase `from` is now `to`'s (phase `from` is already out of the list or renamed):
/// the elements, the views and the templates. Nothing is taken down before it was made.
pub(crate) fn move_phase(m: &mut Model, from: &str, to: Option<&str>) {
    let Some(to) = to else { return };
    for key in [CREATED, DEMOLISHED] {
        set_held(m, key, from, to);
    }
    for g in m.elements.values_mut().filter_map(crate::graphics::graphics_mut) {
        if g.phase.as_deref() == Some(from) {
            g.phase = Some(to.into());
        }
    }
    for t in m.view_templates.values_mut() {
        if t.graphics.phase.as_deref() == Some(from) {
            t.graphics.phase = Some(to.into());
        }
    }
    schedules(m).filter(|sc| sc.phase.as_deref() == Some(from)).for_each(|sc| sc.phase = Some(to.into()));
    // A floor's, a wall's and a ceiling's composition snapshots follow their phase; one landing on a
    // phase that already has a snapshot replaces it, as it was the build-up in force from
    // `from` on.
    for e in m.elements.values_mut() {
        macro_rules! follow {
            ($x:expr) => {
                if $x.compositions.iter().any(|c| c.phase == from) {
                    $x.compositions.retain(|c| c.phase != to);
                    for c in $x.compositions.iter_mut().filter(|c| c.phase == from) {
                        c.phase = to.into();
                    }
                    let phases = m.phases.clone();
                    $x.compositions.sort_by_key(|c| phases.iter().position(|p| p == &c.phase).unwrap_or(usize::MAX));
                }
            };
        }
        match e {
            Element::Floor(f) => follow!(f),
            Element::Wall(w) => follow!(w),
            Element::Ceiling(c) => follow!(c),
            _ => {}
        }
    }
    // An outline snapshot follows its phase the same way: one landing on a phase that
    // already has a snapshot replaces it, as it was the division in force from `from` on.
    for e in m.elements.values_mut() {
        let outlines = match e {
            Element::Floor(f) => &mut f.outlines,
            Element::Wall(w) => &mut w.outlines,
            Element::Ceiling(c) => &mut c.outlines,
            _ => continue,
        };
        if outlines.iter().any(|c| c.phase == from) {
            outlines.retain(|c| c.phase != to);
            for c in outlines.iter_mut().filter(|c| c.phase == from) {
                c.phase = to.into();
            }
            let phases = m.phases.clone();
            outlines.sort_by_key(|c| phases.iter().position(|p| p == &c.phase).unwrap_or(usize::MAX));
        }
    }
    // A member's finish snapshots follow their phase the same way.
    for e in m.elements.values_mut() {
        let compositions = match e {
            Element::StructuralColumn(c) => &mut c.compositions,
            Element::Beam(r) => &mut r.compositions,
            _ => continue,
        };
        if compositions.iter().any(|c| c.phase == from) {
            compositions.retain(|c| c.phase != to);
            for c in compositions.iter_mut().filter(|c| c.phase == from) {
                c.phase = to.into();
            }
            let phases = m.phases.clone();
            compositions.sort_by_key(|c| phases.iter().position(|p| p == &c.phase).unwrap_or(usize::MAX));
        }
    }
    // A member's finish snapshots follow their phase the same way.
    for e in m.elements.values_mut() {
        let compositions = match e {
            Element::StructuralColumn(c) => &mut c.compositions,
            Element::Beam(r) => &mut r.compositions,
            _ => continue,
        };
        if compositions.iter().any(|c| c.phase == from) {
            compositions.retain(|c| c.phase != to);
            for c in compositions.iter_mut().filter(|c| c.phase == from) {
                c.phase = to.into();
            }
            let phases = m.phases.clone();
            compositions.sort_by_key(|c| phases.iter().position(|p| p == &c.phase).unwrap_or(usize::MAX));
        }
    }
    rename_in_rules(m, CREATED, from, to);
    rename_in_rules(m, DEMOLISHED, from, to);
    // Taken down where they were made, at the earliest: where a door or window is made is where its wall is.
    let at = |n: &str| m.phases.iter().position(|p| p == n);
    let early: Vec<(Id, String)> = m
        .elements
        .iter()
        .filter_map(|(id, e)| {
            let down = e.params()?.get(DEMOLISHED)?.as_str().and_then(at)?;
            let made = value(m, e, CREATED).and_then(at).unwrap_or(0);
            (down < made).then(|| (*id, m.phases.get(made).cloned().unwrap_or_default()))
        })
        .collect();
    for (id, name) in early {
        if let Some(params) = m.elements.get_mut(id).and_then(Element::params_mut) {
            params.insert(DEMOLISHED.into(), Value::String(name));
        }
    }
    // In group types likewise, a door's or a window's wall a member of its type.
    let phases = m.phases.clone();
    let at = |v: Option<&Value>| v.and_then(Value::as_str).and_then(|n| phases.iter().position(|p| p == n));
    for t in m.model_groups.values_mut().chain(m.detail_groups.values_mut()) {
        let made: BTreeMap<Guid, usize> = t.members.iter().filter_map(|x| Some((x.guid, at(x.element.params()?.get(CREATED))?))).collect();
        for x in &mut t.members {
            let own = made.get(&x.guid);
            let made = own.or_else(|| match &x.element {
                Element::Door(o) | Element::Window(o) => made.get(&o.host),
                _ => None,
            });
            let made = made.copied().unwrap_or(0);
            if let Some(params) = x.element.params_mut()
                && at(params.get(DEMOLISHED)).is_some_and(|down| down < made)
            {
                params.insert(DEMOLISHED.into(), Value::String(phases.get(made).cloned().unwrap_or_default()));
            }
        }
    }
}

/// The rules of view filters and schedules that say field `field` is `old` say it is `new`.
fn rename_in_rules(m: &mut Model, field: &str, old: &str, new: &str) {
    let swap = |f: &mut crate::schedule::Filter| {
        if f.field == field && f.value.as_str() == Some(old) {
            f.value = Value::String(new.into());
        }
    };
    m.view_filters.values_mut().flat_map(|v| v.rules.iter_mut()).for_each(swap);
    for e in m.elements.values_mut() {
        if let Element::Schedule(sc) = e {
            sc.filters.iter_mut().for_each(swap);
        }
    }
}

/// Option `option` of set `set` is gone: no view or template chooses it.
pub(crate) fn forget_option(m: &mut Model, set: &str, option: &str) {
    let forget = |g: &mut Graphics| {
        if g.options.get(set).is_some_and(|o| o == option) {
            g.options.remove(set);
        }
    };
    m.elements.values_mut().filter_map(crate::graphics::graphics_mut).for_each(forget);
    m.view_templates.values_mut().for_each(|t| forget(&mut t.graphics));
    schedules(m).for_each(|sc| {
        if sc.options.get(set).is_some_and(|o| o == option) {
            sc.options.remove(set);
        }
    });
}

/// Option `old` of set `set` is `new` now: in the set, in the elements in it and in the views that choose it.
pub(crate) fn rename_option(m: &mut Model, set: &str, old: &str, new: &str) {
    m.library.renamed(&crate::library::Kind::DesignOption, &format!("{set}: {old}"), &format!("{set}: {new}"));
    if let Some(s) = m.option_sets.get_mut(set) {
        for o in s.options.iter_mut().filter(|o| *o == old) {
            *o = new.into();
        }
        if s.primary == old {
            s.primary = new.into();
        }
    }
    set_held(m, OPTION, &format!("{set}: {old}"), &format!("{set}: {new}"));
    rename_in_rules(m, OPTION, &format!("{set}: {old}"), &format!("{set}: {new}"));
    let choose = |g: &mut Graphics| {
        if let Some(o) = g.options.get_mut(set).filter(|o| *o == old) {
            *o = new.into();
        }
    };
    m.elements.values_mut().filter_map(crate::graphics::graphics_mut).for_each(choose);
    m.view_templates.values_mut().for_each(|t| choose(&mut t.graphics));
    schedules(m).filter_map(|sc| sc.options.get_mut(set)).filter(|o| *o == old).for_each(|o| *o = new.into());
}

/// Set `old` is `new` now: its options, the elements in them and the views that choose among them.
pub(crate) fn rename_set(m: &mut Model, old: &str, new: &str) {
    m.library.set_renamed(old, new);
    let Some(s) = m.option_sets.remove(old) else { return };
    for o in &s.options {
        set_held(m, OPTION, &format!("{old}: {o}"), &format!("{new}: {o}"));
    }
    for o in &s.options {
        rename_in_rules(m, OPTION, &format!("{old}: {o}"), &format!("{new}: {o}"));
    }
    m.option_sets.insert(new.into(), s);
    let choose = |g: &mut Graphics| {
        if let Some(o) = g.options.remove(old) {
            g.options.insert(new.into(), o);
        }
    };
    m.elements.values_mut().filter_map(crate::graphics::graphics_mut).for_each(choose);
    m.view_templates.values_mut().for_each(|t| choose(&mut t.graphics));
    schedules(m).for_each(|sc| {
        if let Some(o) = sc.options.remove(old) {
            sc.options.insert(new.into(), o);
        }
    });
}

/// Set `set` is gone: no view chooses among its options.
pub(crate) fn forget_set(m: &mut Model, set: &str) {
    m.elements.values_mut().filter_map(crate::graphics::graphics_mut).for_each(|g| {
        g.options.remove(set);
    });
    m.view_templates.values_mut().for_each(|t| {
        t.graphics.options.remove(set);
    });
    schedules(m).for_each(|sc| {
        sc.options.remove(set);
    });
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use crate::engine::Session;
    use crate::geom::P2;
    use crate::graphics::testing::{PAPER, drawn_near, house, lines, owned, plan, run};
    use crate::model::Element;
    use crate::render::Rgb;

    /// The parameters an element holds, null when none.
    fn params(s: &Session, id: u64) -> Value {
        s.model.elements.get(id).and_then(Element::params).filter(|p| !p.is_empty()).map_or(Value::Null, |p| json!(p))
    }

    /// The walls of `house`: the first existing, the second new, the third demolished (made existing,
    /// taken down in the new phase), the fourth temporary (made and taken down in the new phase).
    fn phased_house(s: &mut Session) -> Vec<u64> {
        let walls = house(s);
        run(s, "modify", json!({"id": walls[1], "params": {"Phase Created": "New Construction"}}));
        run(s, "modify", json!({"id": walls[2], "params": {"Phase Demolished": "New Construction"}}));
        run(s, "modify", json!({"id": walls[3], "params": {"Phase Created": "New Construction", "Phase Demolished": "New Construction"}}));
        walls
    }

    /// Which of `walls` the plan of Level 1 draws.
    fn shown(s: &Session, walls: &[u64]) -> Vec<bool> {
        let d = plan(s, 100000);
        walls.iter().map(|w| !owned(&d, *w).is_empty()).collect()
    }

    #[test]
    fn shafts_cut_only_from_creation_through_their_demolition_phase() {
        let mut s = Session::new();
        let face = [[0.0, 0.0, 0.0], [1000.0, 0.0, 0.0], [1000.0, 1000.0, 0.0], [0.0, 1000.0, 0.0]];
        let area = |pieces: &[Vec<P2>]| pieces.iter().map(|r| crate::geom::area(r).abs()).sum::<f64>();
        let shaft =
            run(&mut s, "shaft", json!({"boundary": [[250, 250], [750, 250], [750, 750], [250, 750]], "level": "Level 1", "height": 3000}))
                ["id"]
                .as_u64()
                .unwrap();
        let before = area(&s.model.less_shafts(&face, 200.0).0);
        assert!((before - 750_000.0).abs() < 1.0, "the existing shaft cuts its 500 x 500 opening: {before}");

        // The shaft remains a cutter in its demolition phase, then stops cutting in later phases.
        run(&mut s, "modify", json!({"id": shaft, "params": {"Phase Demolished": "New Construction"}}));
        let complete = crate::graphics::Graphics {
            phase: Some("New Construction".into()),
            phase_filter: Some("Show Complete".into()),
            ..Default::default()
        };
        assert!(crate::graphics::omitted_by_phase(&s.model, &complete).contains(&shaft));
        let hidden_demolition = crate::graphics::shafts_not_cutting(&s.model, &complete);
        assert!(hidden_demolition.contains(&shaft), "a phase filter that hides demolition must also remove its cut");
        assert!((area(&s.model.less_shafts_omitting(&face, 200.0, Some(&hidden_demolition)).0) - 1_000_000.0).abs() < 1.0);
        let demolition_view = crate::graphics::Graphics {
            phase: Some("New Construction".into()),
            phase_filter: Some("Show Previous + Demolished".into()),
            ..Default::default()
        };
        let shown_demolition = crate::graphics::shafts_not_cutting(&s.model, &demolition_view);
        assert!(!shown_demolition.contains(&shaft), "a displayed demolition must retain its cut for the demolition view");
        assert!((area(&s.model.less_shafts_omitting(&face, 200.0, Some(&shown_demolition)).0) - before).abs() < 1.0);
        run(&mut s, "phase", json!({"name": "Renovation"}));
        let renovated = crate::graphics::Graphics { phase: Some("Renovation".into()), ..Default::default() };
        let no_longer_cutting = crate::graphics::shafts_not_cutting(&s.model, &renovated);
        assert!(no_longer_cutting.contains(&shaft), "a demolished shaft must stop cutting after its demolition phase");
        assert!((area(&s.model.less_shafts_omitting(&face, 200.0, Some(&no_longer_cutting)).0) - 1_000_000.0).abs() < 1.0);

        // A shaft created during New Construction is not a cutter in an Existing view, but is in
        // its creation phase. The phase stamp is supplied by the ordinary session mechanism.
        run(&mut s, "phase", json!({"now": "New Construction"}));
        let new_shaft =
            run(&mut s, "shaft", json!({"boundary": [[100, 100], [200, 100], [200, 200], [100, 200]], "level": "Level 1", "height": 3000}))
                ["id"]
                .as_u64()
                .unwrap();
        assert_eq!(params(&s, new_shaft), json!({"Phase Created": "New Construction"}));
        let existing = crate::graphics::Graphics { phase: Some("Existing".into()), ..Default::default() };
        let not_created = crate::graphics::shafts_not_cutting(&s.model, &existing);
        assert!(not_created.contains(&new_shaft));
        let small_face = [[50.0, 50.0, 0.0], [250.0, 50.0, 0.0], [250.0, 250.0, 0.0], [50.0, 250.0, 0.0]];
        assert!((area(&s.model.less_shafts_omitting(&small_face, 200.0, Some(&not_created)).0) - 40_000.0).abs() < 1.0);
        let renovation = crate::graphics::Graphics { phase: Some("New Construction".into()), ..Default::default() };
        let active = crate::graphics::shafts_not_cutting(&s.model, &renovation);
        assert!(!active.contains(&new_shaft));
        assert!((area(&s.model.less_shafts_omitting(&small_face, 200.0, Some(&active)).0) - 30_000.0).abs() < 1.0);
    }

    #[test]
    fn closing_a_shaft_keeps_the_opening_in_demolition_phase_and_restores_the_floor_afterward() {
        let mut s = Session::new();
        let floor = run(&mut s, "floor", json!({"boundary": [[0, 0], [1000, 0], [1000, 1000], [0, 1000]], "level": "Level 1"}))["id"]
            .as_u64()
            .unwrap();
        let shaft = run(&mut s, "shaft", json!({"boundary": [[250, 250], [750, 250], [750, 750], [250, 750]], "floor": floor}))["id"]
            .as_u64()
            .unwrap();
        run(&mut s, "phase", json!({"now": "New Construction"}));
        let result = run(&mut s, "close_shaft", json!({"id": shaft}));
        assert_eq!(result["closed"].as_bool(), Some(true));
        assert_eq!(result["shaft"].as_u64(), Some(shaft));
        assert_eq!(params(&s, shaft), json!({"Phase Demolished": "New Construction"}));
        assert_eq!(s.model.rare("floor").len(), 1, "closing a shaft must not create a duplicate floor patch");
        // The host slab's underside and rise, as floor_slabs_at gives them: the floor is -200..0.
        let face = [[0.0, 0.0, -200.0], [1000.0, 0.0, -200.0], [1000.0, 1000.0, -200.0], [0.0, 1000.0, -200.0]];
        let area = |pieces: &[Vec<P2>]| pieces.iter().map(|r| crate::geom::area(r).abs()).sum::<f64>();
        let demolition = crate::graphics::Graphics { phase: Some("New Construction".into()), ..Default::default() };
        let during_demolition = crate::graphics::shafts_not_cutting(&s.model, &demolition);
        assert!(!during_demolition.contains(&shaft));
        assert!((area(&s.model.less_shafts_omitting(&face, 200.0, Some(&during_demolition)).0) - 750_000.0).abs() < 1.0);
        run(&mut s, "phase", json!({"name": "Renovation", "now": "Renovation"}));
        let renovation = crate::graphics::Graphics { phase: Some("Renovation".into()), ..Default::default() };
        let after_closure = crate::graphics::shafts_not_cutting(&s.model, &renovation);
        assert!(after_closure.contains(&shaft));
        assert!((area(&s.model.less_shafts_omitting(&face, 200.0, Some(&after_closure)).0) - 1_000_000.0).abs() < 1.0);
        assert_eq!(s.phase.as_deref(), Some("Renovation"));
        assert!(s.demolish.is_none());
    }

    #[test]
    fn a_project_starts_with_three_phases_and_the_phase_filters_that_show_them_in_its_language() {
        let s = Session::new();
        assert_eq!(s.model.phases, ["Existing", "Demolition", "New Construction"]);
        let names: Vec<&str> = s.model.phase_filters.keys().map(String::as_str).collect();
        assert_eq!(names, ["Show All", "Show Complete", "Show New", "Show Previous + Demolished", "Show Previous + New"]);
        let mut p = Session::new();
        run(&mut p, "new", json!({"language": "pt"}));
        assert_eq!(p.model.phases, ["Existente", "Demolição", "Nova construção"]);
        assert!(p.model.phase_filters.contains_key("Mostrar tudo"));
        assert_eq!(run(&mut p, "phase", json!({}))["phases"], json!(["Existente", "Demolição", "Nova construção"]));
    }

    #[test]
    fn what_a_session_makes_is_in_the_phase_it_is_in_and_the_first_phase_is_no_value_at_all() {
        let mut s = Session::new();
        let walls = house(&mut s);
        assert_eq!(params(&s, walls[0]), Value::Null);
        run(&mut s, "phase", json!({"now": "New Construction"}));
        let made = run(&mut s, "wall", json!({"points": [[0, 7000], [3000, 7000]]}))["ids"][0].as_u64().unwrap();
        assert_eq!(params(&s, made), json!({"Phase Created": "New Construction"}));
        // A copy made in the first phase is existing, whatever it was copied from.
        run(&mut s, "phase", json!({"now": "Existing"}));
        let copy = run(&mut s, "copy", json!({"ids": [made], "by": [0, 1000]}))["ids"][0].as_u64().unwrap();
        assert_eq!(params(&s, copy), Value::Null);
        run(&mut s, "phase", json!({"now": null}));
        let again = run(&mut s, "copy", json!({"ids": [made], "by": [0, 2000]}))["ids"][0].as_u64().unwrap();
        assert_eq!(params(&s, again), json!({"Phase Created": "New Construction"}), "no phase set: a copy keeps its original's");
        let e = s.execute("phase", &json!({"now": "Nowhere"})).unwrap_err();
        assert!(e.contains("Nowhere"), "{e}");
        assert_eq!(run(&mut s, "phase", json!({}))["now"], Value::Null);
    }

    #[test]
    fn a_view_shows_each_status_of_its_phase_as_its_phase_filter_says() {
        let mut s = Session::new();
        let walls = phased_house(&mut s);
        let both = |s: &mut Session, filter: Value| {
            run(s, "graphics", json!({"view": 100000, "phase_filter": filter}));
            shown(s, &walls)
        };
        // The last phase, and every status as its category does, by default.
        assert_eq!(shown(&s, &walls), [true, true, true, true]);
        assert_eq!(both(&mut s, json!("Show Complete")), [true, true, false, true], "what's demolished is gone");
        assert_eq!(both(&mut s, json!("Show New")), [false, true, false, false]);
        assert_eq!(both(&mut s, json!("Show Previous + Demolished")), [true, false, true, false]);
        // Existing in halftone and demolished dashed in red, as the project's overrides say.
        let d = plan(&s, 100000);
        assert!(lines(&d, walls[2]).contains(&(10, Rgb(200, 40, 30), Some(vec![10.0, 5.0]))), "{:?}", lines(&d, walls[2]));
        assert_eq!(both(&mut s, json!("Show Previous + New")), [true, true, false, true]);
        let d = plan(&s, 100000);
        assert!(lines(&d, walls[0]).contains(&(10, Rgb(140, 140, 140), None)), "{:?}", lines(&d, walls[0]));
        assert!(lines(&d, walls[1]).contains(&(10, Rgb(25, 25, 25), None)));
        // No filter again: as it was.
        assert_eq!(both(&mut s, Value::Null), [true, true, true, true]);
        // An earlier phase: what is made later isn't there, and what is taken down later still stands.
        run(&mut s, "graphics", json!({"view": 100000, "phase": "Existing"}));
        assert_eq!(shown(&s, &walls), [true, false, true, false]);
        // Another view's phase is its own; a section and the 3D view follow the same rules.
        run(&mut s, "graphics", json!({"view": 100001, "phase": "Existing", "phase_filter": "Show New"}));
        assert_eq!(shown(&s, &walls), [true, false, true, false], "Level 1 as it was");
    }

    #[test]
    fn a_wall_taken_down_before_a_phase_is_not_in_it_whatever_the_filter_says() {
        let mut s = Session::new();
        let walls = house(&mut s);
        run(&mut s, "modify", json!({"id": walls[0], "params": {"Phase Demolished": "Demolition"}}));
        // The default view's phase is the last: New Construction, after the demolition.
        assert_eq!(shown(&s, &walls), [false, true, true, true]);
        run(&mut s, "graphics", json!({"view": 100000, "phase": "Demolition"}));
        assert_eq!(shown(&s, &walls), [true, true, true, true], "in the phase it comes down, it still stands");
        run(&mut s, "graphics", json!({"view": 100000, "phase": "Existing", "phase_filter": "Show New"}));
        assert_eq!(shown(&s, &walls), [true, true, true, true], "made in the first phase, they are new in it");
        run(&mut s, "graphics", json!({"view": 100000, "phase": "New Construction", "phase_filter": "Show New"}));
        assert_eq!(shown(&s, &walls), [false, false, false, false], "and existing in the last, where the first came down");
    }

    #[test]
    fn a_door_with_no_phase_of_its_own_follows_its_wall() {
        let mut s = Session::new();
        let walls = house(&mut s);
        let door = run(&mut s, "door", json!({"at": [2000, 0]}))["id"].as_u64().unwrap();
        run(&mut s, "modify", json!({"id": walls[0], "params": {"Phase Demolished": "New Construction"}}));
        run(&mut s, "graphics", json!({"view": 100000, "phase_filter": "Show Complete"}));
        let d = plan(&s, 100000);
        assert!(owned(&d, walls[0]).is_empty() && owned(&d, door).is_empty(), "taken down with its wall");
        assert_eq!(drawn_near(&d, P2(2000.0, 0.0), 100.0), 0, "and nothing of its opening is left where it was");
        // Its own say beats its wall's: made in the first phase, while its wall is made in the second.
        run(&mut s, "modify", json!({"id": walls[0], "params": {"Phase Created": "New Construction", "Phase Demolished": null}}));
        run(&mut s, "modify", json!({"id": door, "params": {"Phase Created": "Existing"}}));
        run(&mut s, "graphics", json!({"view": 100000, "phase": "Existing", "phase_filter": null}));
        let d = plan(&s, 100000);
        assert!(owned(&d, walls[0]).is_empty() && !owned(&d, door).is_empty(), "there before the wall it's in");
    }

    #[test]
    fn phase_filters_and_overrides_are_the_projects_to_change() {
        let mut s = Session::new();
        let walls = phased_house(&mut s);
        let r = run(
            &mut s,
            "phase_filter",
            json!({"name": "Renovation", "new": "overridden", "existing": "by-category", "demolished": "not-displayed", "temporary": "not-displayed"}),
        );
        assert_eq!(
            r["filter"],
            json!({"new": "overridden", "existing": "by-category", "demolished": "not-displayed", "temporary": "not-displayed"})
        );
        run(&mut s, "phase", json!({"overrides": {"new": {"cut": {"color": [0, 0, 200]}}}}));
        run(&mut s, "graphics", json!({"view": 100000, "phase_filter": "Renovation"}));
        assert_eq!(shown(&s, &walls), [true, true, false, false]);
        assert!(lines(&plan(&s, 100000), walls[1]).contains(&(10, Rgb(0, 0, 200), None)));
        assert!(lines(&plan(&s, 100000), walls[0]).contains(&(10, Rgb(25, 25, 25), None)));
        // The built-in ones can change too, and a filter in use can't go.
        run(&mut s, "phase_filter", json!({"name": "Show New", "existing": "overridden"}));
        let e = s.execute("phase_filter", &json!({"name": "Renovation", "delete": true})).unwrap_err();
        assert!(e.contains("Level 1"), "{e}");
        run(&mut s, "graphics", json!({"view": 100000, "phase_filter": null}));
        run(&mut s, "phase_filter", json!({"name": "Renovation", "delete": true}));
        assert!(!s.model.phase_filters.contains_key("Renovation"));
        // Overrides don't hide: a phase filter does, by not displaying.
        let e = s.execute("phase", &json!({"overrides": {"existing": {"hidden": true}}})).unwrap_err();
        assert!(e.contains("hid"), "{e}");
    }

    #[test]
    fn phases_are_added_in_order_renamed_with_what_holds_them_and_deleted_into_another() {
        let mut s = Session::new();
        let walls = phased_house(&mut s);
        run(&mut s, "phase", json!({"name": "Furniture"}));
        run(&mut s, "phase", json!({"name": "Landscape", "after": "Furniture"}));
        assert_eq!(s.model.phases, ["Existing", "Demolition", "New Construction", "Furniture", "Landscape"]);
        run(&mut s, "graphics", json!({"view": 100000, "phase": "New Construction"}));
        run(&mut s, "phase", json!({"now": "New Construction"}));
        let r = run(&mut s, "phase", json!({"name": "New Construction", "rename": "Works"}));
        assert_eq!((r["now"].clone(), r["phases"][2].clone()), (json!("Works"), json!("Works")));
        assert_eq!(params(&s, walls[1]), json!({"Phase Created": "Works"}));
        assert_eq!(params(&s, walls[3]), json!({"Phase Created": "Works", "Phase Demolished": "Works"}));
        let Some(Element::Level(l)) = s.model.elements.get(100000) else { panic!("level") };
        assert_eq!(l.graphics.phase.as_deref(), Some("Works"), "views follow it");
        // Taken out, into another: its elements are made, and taken down, in that one.
        run(&mut s, "phase", json!({"name": "Works", "delete": true, "into": "Demolition"}));
        assert_eq!(s.model.phases, ["Existing", "Demolition", "Furniture", "Landscape"]);
        assert_eq!(params(&s, walls[1]), json!({"Phase Created": "Demolition"}));
        assert_eq!(params(&s, walls[3]), json!({"Phase Created": "Demolition", "Phase Demolished": "Demolition"}));
        let Some(Element::Level(l)) = s.model.elements.get(100000) else { panic!("level") };
        assert_eq!(l.graphics.phase.as_deref(), Some("Demolition"));
        assert_eq!(run(&mut s, "phase", json!({}))["now"], json!("Demolition"));
        // Mistakes say what's wrong, and change nothing.
        let before = s.model.clone();
        let mut bad = |p: Value, says: &str| {
            let e = s.execute("phase", &p).unwrap_err();
            assert!(e.contains(says), "{p}: {e}");
        };
        bad(json!({"name": "Furniture"}), "already");
        bad(json!({"name": "New", "before": "Nowhere"}), "Nowhere");
        bad(json!({"name": "New", "before": "Existing", "after": "Furniture"}), "before");
        bad(json!({"name": "Nowhere", "rename": "X"}), "Nowhere");
        bad(json!({"name": "Furniture", "rename": "Existing"}), "Existing");
        bad(json!({"name": "Furniture", "rename": ""}), "name");
        bad(json!({"name": "Demolition", "delete": true}), "into");
        bad(json!({"name": "Demolition", "delete": true, "into": "Demolition"}), "into");
        bad(json!({"name": "Furniture", "delete": true, "into": "Nowhere"}), "Nowhere");
        bad(json!({"name": "  "}), "name");
        bad(json!({"now": 5}), "now");
        bad(json!({"overrides": 5}), "overrides");
        bad(json!({"overrides": {"future": {}}}), "future");
        assert_eq!(*s.model, *before);
        // The last phase can't go, nor the only one.
        run(&mut s, "phase", json!({"name": "Landscape", "delete": true, "into": "Furniture"}));
        run(&mut s, "phase", json!({"name": "Furniture", "delete": true, "into": "Demolition"}));
        run(&mut s, "phase", json!({"name": "Demolition", "delete": true, "into": "Existing"}));
        let e = s.execute("phase", &json!({"name": "Existing", "delete": true, "into": "Existing"})).unwrap_err();
        assert!(e.contains("only"), "{e}");
    }

    #[test]
    fn phases_are_fields_of_their_elements_for_schedules_and_view_filters() {
        let mut s = Session::new();
        let walls = phased_house(&mut s);
        let r =
            run(&mut s, "schedule", json!({"name": "Phasing", "category": "walls", "fields": ["Id", "Phase Created", "Phase Demolished"]}));
        let rows = r["rows"].as_array().unwrap();
        let id = |w: u64| json!(w as f64);
        assert_eq!(rows[0], json!([id(walls[0]), "Existing", null]), "no value is the first phase");
        assert_eq!(rows[1], json!([id(walls[1]), "New Construction", null]));
        assert_eq!(rows[2], json!([id(walls[2]), "Existing", "New Construction"]));
        let r = run(
            &mut s,
            "filter",
            json!({"name": "New work", "categories": ["walls"], "rules": [{"field": "Phase Created", "op": "equals", "value": "New Construction"}]}),
        );
        assert_eq!(r["matches"], json!([walls[1], walls[3]]));
        let r = run(
            &mut s,
            "filter",
            json!({"name": "Coming down", "categories": ["walls"], "rules": [{"field": "Phase Demolished", "op": "has-value"}]}),
        );
        assert_eq!(r["matches"], json!([walls[2], walls[3]]));
        // A project parameter can't take the name.
        let e = s.execute("parameter", &json!({"name": "Phase Created", "categories": ["wall"]})).unwrap_err();
        assert!(e.contains("Phase Created"), "{e}");
    }

    #[test]
    fn an_element_is_made_in_a_phase_the_project_has_and_taken_down_after_it() {
        let mut s = Session::new();
        let walls = house(&mut s);
        let before = s.model.clone();
        let mut bad = |p: Value, says: &str| {
            let e = s.execute("modify", &json!({"id": walls[0], "params": p})).unwrap_err();
            assert!(e.contains(says), "{p}: {e}");
        };
        bad(json!({"Phase Created": "Nowhere"}), "Nowhere");
        bad(json!({"Phase Created": 5}), "Phase Created");
        bad(json!({"Phase Demolished": "Nowhere"}), "Phase Demolished");
        bad(json!({"Phase Created": "New Construction", "Phase Demolished": "Existing"}), "before");
        bad(json!({"Design Option": "A"}), "Design Option");
        bad(json!({"Design Option": "Nowhere: A"}), "Nowhere");
        assert_eq!(*s.model, *before);
        // A door's phase isn't a project parameter either way; rooms and the others hold them.
        let room = run(&mut s, "room", json!({"point": [4000, 3000]}))["id"].as_u64().unwrap();
        run(&mut s, "modify", json!({"id": room, "params": {"Phase Created": "New Construction"}}));
        // Saved with the project and read back.
        let path = std::env::temp_dir().join(format!("bimcraft-phase-{}.bimcraft", std::process::id()));
        run(&mut s, "graphics", json!({"view": 100000, "phase": "Existing", "phase_filter": "Show New"}));
        run(&mut s, "save", json!({"path": path.to_str().unwrap()}));
        let mut t = Session::new();
        run(&mut t, "open", json!({"path": path.to_str().unwrap()}));
        let _ = std::fs::remove_file(&path);
        assert_eq!(t.model, s.model);
        assert_eq!(t.model.phases, ["Existing", "Demolition", "New Construction"]);
    }

    #[test]
    fn design_options_show_in_the_views_that_show_them_the_primary_unless_a_view_chooses() {
        let mut s = Session::new();
        let walls = house(&mut s);
        let r = run(&mut s, "option", json!({"set": "Facade", "options": ["Brick", "Glass"]}));
        assert_eq!((r["options"].clone(), r["primary"].clone()), (json!(["Brick", "Glass"]), json!("Brick")));
        run(&mut s, "modify", json!({"ids": [walls[0]], "params": {"Design Option": "Facade: Brick"}}));
        run(&mut s, "modify", json!({"ids": [walls[2]], "params": {"Design Option": "Facade: Glass"}}));
        // The primary shows by default; what is in no option shows in all.
        assert_eq!(shown(&s, &walls), [true, true, false, true]);
        run(&mut s, "graphics", json!({"view": 100000, "options": {"Facade": "Glass"}}));
        assert_eq!(shown(&s, &walls), [false, true, true, true]);
        // Another view is its own, and null takes the choice back.
        run(&mut s, "graphics", json!({"view": 100001, "options": {"Facade": "Brick"}}));
        assert_eq!(shown(&s, &walls), [false, true, true, true]);
        run(&mut s, "graphics", json!({"view": 100000, "options": {"Facade": null}}));
        assert_eq!(shown(&s, &walls), [true, true, false, true]);
        // Changing the primary changes what views that don't choose show.
        run(&mut s, "option", json!({"set": "Facade", "primary": "Glass"}));
        assert_eq!(shown(&s, &walls), [false, true, true, true]);
        // What a session makes while an option is active is in it, doors with their walls.
        run(&mut s, "option", json!({"now": "Facade: Brick"}));
        let made = run(&mut s, "wall", json!({"points": [[0, 7000], [3000, 7000]]}))["ids"][0].as_u64().unwrap();
        assert_eq!(params(&s, made), json!({"Design Option": "Facade: Brick"}));
        let door = run(&mut s, "door", json!({"at": [2000, 0]}))["id"].as_u64().unwrap();
        run(&mut s, "option", json!({"now": null}));
        run(&mut s, "modify", json!({"id": door, "params": {"Design Option": null}}));
        let d = plan(&s, 100000);
        assert!(owned(&d, walls[0]).is_empty() && owned(&d, door).is_empty(), "a door follows its wall into its option");
        assert_eq!(drawn_near(&d, P2(2000.0, 0.0), 100.0), 0, "and leaves no opening behind");
    }

    #[test]
    fn an_option_set_changes_only_by_rules_that_keep_what_is_in_it() {
        let mut s = Session::new();
        let walls = house(&mut s);
        run(&mut s, "option", json!({"set": "Facade", "options": ["Brick", "Glass"]}));
        run(&mut s, "modify", json!({"id": walls[0], "params": {"Design Option": "Facade: Glass"}}));
        let before = s.model.clone();
        let mut bad = |p: Value, says: &str| {
            let e = s.execute("option", &p).unwrap_err();
            assert!(e.contains(says), "{p}: {e}");
        };
        bad(json!({"set": "Facade", "options": ["Brick"]}), "Glass");
        bad(json!({"set": "Facade", "primary": "Nowhere"}), "Nowhere");
        bad(json!({"set": "Facade", "options": []}), "options");
        bad(json!({"set": "Facade", "options": ["A", "A"]}), "twice");
        bad(json!({"set": "A:B", "options": ["x"]}), "colon");
        bad(json!({"set": "Roof", "options": ["x: y"]}), "colon");
        bad(json!({"set": "Roof"}), "options");
        bad(json!({"set": "Nowhere", "delete": true}), "Nowhere");
        bad(json!({"now": "Nowhere: A"}), "Nowhere");
        bad(json!({"now": 5}), "now");
        bad(json!({}), "set");
        assert_eq!(*s.model, *before);
        // Renamed, the elements follow.
        run(&mut s, "option", json!({"set": "Facade", "option": "Glass", "rename": "Curtain wall"}));
        assert_eq!(params(&s, walls[0]), json!({"Design Option": "Facade: Curtain wall"}));
        run(&mut s, "option", json!({"set": "Facade", "rename": "Envelope"}));
        assert_eq!(params(&s, walls[0]), json!({"Design Option": "Envelope: Curtain wall"}));
        assert!(s.model.option_sets.contains_key("Envelope"));
    }

    #[test]
    fn accepting_the_primary_keeps_its_elements_in_the_model_and_takes_the_others_away() {
        let mut s = Session::new();
        let walls = house(&mut s);
        let door = run(&mut s, "door", json!({"at": [2000, 0]}))["id"].as_u64().unwrap();
        run(&mut s, "option", json!({"set": "Facade", "options": ["Brick", "Glass"], "primary": "Glass"}));
        run(&mut s, "modify", json!({"id": walls[0], "params": {"Design Option": "Facade: Brick"}}));
        run(&mut s, "modify", json!({"id": walls[2], "params": {"Design Option": "Facade: Glass"}}));
        let r = run(&mut s, "option", json!({"set": "Facade", "accept": true}));
        assert!(
            r["deleted"].as_array().unwrap().contains(&json!(walls[0])) && r["deleted"].as_array().unwrap().contains(&json!(door)),
            "{r}"
        );
        assert!(!s.model.elements.contains_key(walls[0]), "the brick wall and its door went");
        assert_eq!(params(&s, walls[2]), Value::Null, "the glass wall is in the model now");
        assert!(s.model.option_sets.is_empty());
        // Deleting a set takes its elements, undoably.
        run(&mut s, "option", json!({"set": "Roof", "options": ["Hip", "Gable"]}));
        run(&mut s, "modify", json!({"id": walls[1], "params": {"Design Option": "Roof: Gable"}}));
        run(&mut s, "option", json!({"set": "Roof", "delete": true}));
        assert!(!s.model.elements.contains_key(walls[1]));
        run(&mut s, "undo", json!({}));
        assert!(s.model.elements.contains_key(walls[1]) && s.model.option_sets.contains_key("Roof"));
    }

    #[test]
    fn templates_control_a_views_phase_and_its_options() {
        let mut s = Session::new();
        let walls = phased_house(&mut s);
        run(&mut s, "option", json!({"set": "Facade", "options": ["Brick", "Glass"]}));
        run(&mut s, "modify", json!({"id": walls[0], "params": {"Design Option": "Facade: Glass"}}));
        run(
            &mut s,
            "graphics",
            json!({"view": 100000, "phase": "Existing", "phase_filter": "Show Complete", "options": {"Facade": "Glass"}}),
        );
        let r = run(&mut s, "template", json!({"name": "Survey", "from": 100000}));
        assert_eq!(
            r["controls"],
            json!(["categories", "filters", "range", "phase", "options", "scale", "detail", "style", "background_grid", "stairs"])
        );
        assert_eq!(
            (r["phase"].clone(), r["phase_filter"].clone(), r["options"].clone()),
            (json!("Existing"), json!("Show Complete"), json!({"Facade": "Glass"}))
        );
        run(&mut s, "graphics", json!({"view": 100001, "template": "Survey"}));
        let g = run(&mut s, "graphics", json!({"view": 100001}));
        assert_eq!((g["phase"].clone(), g["options"].clone()), (json!("Existing"), json!({"Facade": "Glass"})));
        // What it controls isn't the view's to change.
        let e = s.execute("graphics", &json!({"view": 100001, "phase": "New Construction"})).unwrap_err();
        assert!(e.contains("Survey"), "{e}");
        run(&mut s, "template", json!({"name": "Survey", "controls": ["categories"]}));
        run(&mut s, "graphics", json!({"view": 100001, "phase": "New Construction"}));
    }

    #[test]
    fn sections_and_3d_views_follow_their_phase_too_and_graphics_names_only_what_the_project_has() {
        let mut s = Session::new();
        let walls = phased_house(&mut s);
        let section = run(&mut s, "section", json!({"start": [-1000, 3000], "end": [9000, 3000]}))["id"].as_u64().unwrap();
        run(&mut s, "graphics", json!({"view": section, "phase_filter": "Show Complete"}));
        let view = crate::render::section_fit(&s.model, section, 800, 600);
        let d = crate::render::section(&s.model, section, view);
        // The east wall (the second) is new and cut; the west (the fourth) is temporary and cut; both show.
        assert!(!owned(&d, walls[1]).is_empty() && !owned(&d, walls[3]).is_empty());
        run(&mut s, "graphics", json!({"view": section, "phase_filter": "Show New"}));
        let d = crate::render::section(&s.model, section, view);
        assert!(!owned(&d, walls[1]).is_empty() && owned(&d, walls[3]).is_empty(), "only what's new");
        // The 3D view: nothing of any wall in a phase before any was made but the first's.
        run(&mut s, "graphics", json!({"view": "{3D}", "phase": "Existing", "phase_filter": "Show New"}));
        let shown = |pm: &tiny_skia::Pixmap| pm.pixels().iter().filter(|c| (c.red(), c.green(), c.blue()) != (255, 255, 255)).count();
        let path = std::env::temp_dir().join(format!("bimcraft-phase3d-{}.png", std::process::id()));
        run(&mut s, "render", json!({"view": "{3D}", "width": 200, "height": 150, "path": path.to_str().unwrap()}));
        let pm = tiny_skia::Pixmap::load_png(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        let in_the_first = shown(&pm);
        assert!(in_the_first > 100, "the walls made in the first phase stand in it, new there");
        // The scene's geometry is the view's own phase: the walls made later aren't in it at all, so they
        // neither join nor cut the walls that stand there.
        let owners = |s: &Session| {
            crate::view3d::solids_cancellable_for_view(&s.model, s.model.default_3d(), &|| false)
                .unwrap()
                .iter()
                .map(|solid| solid.owner())
                .collect::<std::collections::BTreeSet<_>>()
        };
        let standing = owners(&s);
        assert!(
            standing.contains(&walls[0]) && standing.contains(&walls[2]) && !standing.contains(&walls[1]) && !standing.contains(&walls[3]),
            "in the first phase the first and third walls stand, and the later ones aren't built"
        );
        // In the last phase only the second wall is new. Its drawn area isn't compared with the first phase's:
        // built without the walls it joins, it stands whole, and can cover as much of the picture as two walls did.
        run(&mut s, "graphics", json!({"view": "{3D}", "phase": "New Construction"}));
        run(&mut s, "render", json!({"view": "{3D}", "width": 200, "height": 150, "path": path.to_str().unwrap()}));
        let pm = tiny_skia::Pixmap::load_png(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        let in_the_last = shown(&pm);
        assert!(in_the_last > 100, "the second wall stands in the last phase, new there");
        let standing = owners(&s);
        assert!(
            standing.contains(&walls[1]) && !standing.contains(&walls[0]) && !standing.contains(&walls[2]) && !standing.contains(&walls[3]),
            "in the last phase only the second wall is new, and the others aren't built"
        );
        // Named in a view, a phase, a filter, a set and its option must be the project's.
        let mut bad = |p: Value, says: &str| {
            let e = s.execute("graphics", &p).unwrap_err();
            assert!(e.contains(says), "{p}: {e}");
        };
        bad(json!({"view": 100000, "phase": "Nowhere"}), "Nowhere");
        bad(json!({"view": 100000, "phase_filter": "Nope"}), "Nope");
        bad(json!({"view": 100000, "options": {"Nope": "x"}}), "Nope");
        bad(json!({"view": 100000, "phase": 5}), "phase");
        bad(json!({"view": 100000, "options": 5}), "options");
        bad(json!({"view": 100000, "options": {"Facade": 5}}), "Facade");
        let e = s.execute("option", &json!({"set": "Facade", "options": ["Brick"]})).map(|_| ());
        assert!(e.is_ok());
        let e = s.execute("graphics", &json!({"view": 100000, "options": {"Facade": "Nope"}})).unwrap_err();
        assert!(e.contains("Nope"), "{e}");
    }

    #[test]
    fn a_section_marker_shows_only_in_plans_of_its_phase() {
        let mut s = Session::new();
        house(&mut s);
        // Cut in a plan naming no phase: the marker shows on every plan, as it always has.
        let bare = run(&mut s, "section", json!({"start": [-1000, 3000], "end": [9000, 3000]}))["id"].as_u64().unwrap();
        assert!(!owned(&plan(&s, 100000), bare).is_empty());
        // Set to a phase, it shows only in that phase's plans.
        run(&mut s, "graphics", json!({"view": bare, "phase": "Existing"}));
        assert!(owned(&plan(&s, 100000), bare).is_empty(), "the plan shows the last phase");
        run(&mut s, "graphics", json!({"view": 100000, "phase": "Existing"}));
        assert!(!owned(&plan(&s, 100000), bare).is_empty());
        run(&mut s, "graphics", json!({"view": 100000, "phase": "Demolition"}));
        assert!(owned(&plan(&s, 100000), bare).is_empty());
        // Elevations likewise: born naming no phase, shown everywhere until one is declared.
        let elev = run(&mut s, "elevation", json!({"start": [0, -2000], "end": [8000, -2000]}))["id"].as_u64().unwrap();
        assert!(!owned(&plan(&s, 100000), elev).is_empty(), "no phase declared, shown as today");
        run(&mut s, "graphics", json!({"view": elev, "phase": "Demolition"}));
        assert!(!owned(&plan(&s, 100000), elev).is_empty(), "declared demolition, shown in its plan");
        run(&mut s, "graphics", json!({"view": 100000, "phase": "Existing"}));
        assert!(owned(&plan(&s, 100000), elev).is_empty());

        // No mandatory order. Cuts first, views duplicated after: the twin set to another
        // phase marks only that phase's plan, the original only its own.
        let twin = run(&mut s, "duplicate_view", json!({"view": bare, "mode": "duplicate"}))["id"].as_u64().unwrap();
        run(&mut s, "graphics", json!({"view": twin, "phase": "Demolition"}));
        assert!(!owned(&plan(&s, 100000), bare).is_empty(), "existing plan, existing cut");
        assert!(owned(&plan(&s, 100000), twin).is_empty(), "the demolition twin does not mark it");
        // Views first, cuts after: the plan duplicated and set to its phase, the cut made
        // in it marks that plan and not the other.
        let plan_copy = run(&mut s, "duplicate_view", json!({"view": 100000}))["id"].as_u64().unwrap();
        run(&mut s, "graphics", json!({"view": plan_copy, "phase": "Demolition"}));
        let late = run(&mut s, "section", json!({"start": [-1000, 1000], "end": [9000, 1000]}))["id"].as_u64().unwrap();
        run(&mut s, "graphics", json!({"view": late, "phase": "Demolition"}));
        assert!(!owned(&plan(&s, plan_copy), late).is_empty(), "declared demolition, shown there");
        assert!(!owned(&plan(&s, plan_copy), twin).is_empty(), "and the earlier twin marks it too");
        assert!(owned(&plan(&s, 100000), late).is_empty(), "but not the existing plan");
        assert!(owned(&plan(&s, plan_copy), bare).is_empty(), "nor does the existing cut mark the demolition plan");
    }

    #[test]
    fn inspect_tells_a_projects_phases_phase_filters_overrides_and_option_sets() {
        let mut s = Session::new();
        house(&mut s);
        run(&mut s, "option", json!({"set": "Facade", "options": ["Brick", "Glass"]}));
        let r = run(&mut s, "inspect", json!({}));
        assert_eq!(r["phases"], json!(["Existing", "Demolition", "New Construction"]));
        assert!(r["phase_filters"]["Show All"].is_object() && r["option_sets"]["Facade"]["primary"] == "Brick");
        assert!(r["phase_overrides"]["demolished"]["cut"]["dash"] == "dashed");
    }

    #[test]
    fn a_sheet_prints_each_view_in_its_phase() {
        let mut s = Session::new();
        let walls = phased_house(&mut s);
        run(&mut s, "sheet", json!({"name": "Plans"}));
        run(&mut s, "place", json!({"sheet": "A101", "view": "Level 1"}));
        // The sheet and the viewport.
        let (sheet, vp) = (100006, 100007);
        let colour = |s: &Session| {
            let d = crate::sheet::draw(&s.model, sheet).unwrap();
            let pm = tiny_skia::Pixmap::decode_png(&crate::render::png(&d).unwrap()).unwrap();
            let (v, (ox, oy)) = crate::sheet::frame(&s.model, vp).unwrap();
            let (x, y) = v.px(crate::geom::P2(4000.0, 6000.0));
            let c = pm.pixel((x + ox) as u32, (y + oy) as u32).unwrap();
            Rgb(c.red(), c.green(), c.blue())
        };
        assert_ne!(colour(&s), PAPER, "the third wall stands");
        run(&mut s, "graphics", json!({"view": 100000, "phase_filter": "Show Complete"}));
        assert_eq!(colour(&s), PAPER, "taken down in the new phase");
        let _ = walls;
    }

    #[test]
    fn redoing_leaves_what_was_made_in_the_phase_it_was_made_in() {
        let mut s = Session::new();
        house(&mut s);
        // Made in the first phase, which holds no value; the session is in the last by the time it is redone.
        run(&mut s, "phase", json!({"now": "Existing"}));
        let made = run(&mut s, "wall", json!({"points": [[0, 7000], [3000, 7000]]}))["ids"][0].as_u64().unwrap();
        run(&mut s, "undo", json!({}));
        run(&mut s, "phase", json!({"now": "New Construction"}));
        run(&mut s, "redo", json!({}));
        assert_eq!(params(&s, made), Value::Null, "redone, not made again in the phase the session is in now");
    }

    #[test]
    fn the_default_3d_view_shows_the_last_phase_and_the_primary_options_before_anything_changes_it() {
        use crate::graphics::Look;
        let mut s = Session::new();
        let walls = house(&mut s);
        run(&mut s, "option", json!({"set": "Facade", "options": ["Brick", "Glass"]}));
        run(&mut s, "modify", json!({"id": walls[0], "params": {"Design Option": "Facade: Glass"}}));
        run(&mut s, "modify", json!({"id": walls[1], "params": {"Phase Demolished": "Demolition"}}));
        assert!(s.model.default_3d().is_none());
        let look = Look::of_3d(&s.model);
        let seen: Vec<bool> = walls.iter().map(|w| look.shows(*w)).collect();
        assert_eq!(seen, [false, false, true, true], "one is in an option the view doesn't show, one came down before the last phase");
        // The command that renders it reads the same look: a lone wall in the other option leaves nothing to draw.
        let mut t = Session::new();
        let wall = run(&mut t, "wall", json!({"points": [[0, 0], [4000, 0]]}))["ids"][0].as_u64().unwrap();
        run(&mut t, "option", json!({"set": "Facade", "options": ["Brick", "Glass"]}));
        let path = std::env::temp_dir().join(format!("bimcraft-phase3d-default-{}.png", std::process::id()));
        let drawn = |t: &mut Session| {
            run(t, "render", json!({"view": "{3D}", "width": 200, "height": 150, "path": path.to_str().unwrap()}));
            let pm = tiny_skia::Pixmap::load_png(&path).unwrap();
            // What isn't paper, nor the levels' planes.
            pm.pixels().iter().filter(|c| ![(255, 255, 255), (60, 100, 150)].contains(&(c.red(), c.green(), c.blue()))).count()
        };
        assert!(drawn(&mut t) > 100);
        run(&mut t, "modify", json!({"id": wall, "params": {"Design Option": "Facade: Glass"}}));
        assert_eq!(drawn(&mut t), 0);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn combining_phases_never_leaves_a_wall_taken_down_before_it_was_made() {
        let mut s = Session::new();
        let walls = house(&mut s);
        run(&mut s, "phase", json!({"name": "Furniture"}));
        // Made in the second phase, taken down in the third...
        run(&mut s, "modify", json!({"id": walls[0], "params": {"Phase Created": "Demolition", "Phase Demolished": "New Construction"}}));
        // ...and the second goes into the last: it is made there now, and comes down no earlier than that.
        run(&mut s, "phase", json!({"name": "Demolition", "delete": true, "into": "Furniture"}));
        assert_eq!(params(&s, walls[0]), json!({"Phase Created": "Furniture", "Phase Demolished": "Furniture"}));
    }

    #[test]
    fn a_phase_a_view_shows_is_in_use_and_goes_into_another() {
        let mut s = Session::new();
        house(&mut s);
        run(&mut s, "graphics", json!({"view": 100000, "phase": "New Construction"}));
        let e = s.execute("phase", &json!({"name": "New Construction", "delete": true})).unwrap_err();
        assert!(e.contains("into"), "{e}");
        run(&mut s, "phase", json!({"name": "New Construction", "delete": true, "into": "Existing"}));
        let Some(Element::Level(l)) = s.model.elements.get(100000) else { panic!("level") };
        assert_eq!(l.graphics.phase.as_deref(), Some("Existing"));
    }

    #[test]
    fn a_phase_put_in_before_the_first_leaves_what_was_made_in_the_first_where_it_was() {
        let mut s = Session::new();
        let walls = house(&mut s);
        let door = run(&mut s, "door", json!({"at": [2000, 0]}))["id"].as_u64().unwrap();
        run(&mut s, "phase", json!({"name": "Survey", "before": "Existing"}));
        assert_eq!(s.model.phases, ["Survey", "Existing", "Demolition", "New Construction"]);
        assert_eq!(params(&s, walls[0]), json!({"Phase Created": "Existing"}), "what holds no value was in the first");
        run(&mut s, "graphics", json!({"view": 100000, "phase": "Existing", "phase_filter": "Show New"}));
        assert_eq!(shown(&s, &walls), [true, true, true, true], "made in Existing, they are new in it");
        assert!(!owned(&plan(&s, 100000), door).is_empty());
        run(&mut s, "graphics", json!({"view": 100000, "phase": "Survey", "phase_filter": null}));
        assert_eq!(shown(&s, &walls), [false, false, false, false], "and not there before it was made");
    }

    #[test]
    fn deleting_the_first_phase_takes_what_was_made_in_it_into_the_one_named() {
        let mut s = Session::new();
        let walls = house(&mut s);
        run(&mut s, "modify", json!({"id": walls[1], "params": {"Phase Created": "Demolition"}}));
        // What was made in the first phase is in it, though it holds no value: it has to go somewhere.
        let e = s.execute("phase", &json!({"name": "Existing", "delete": true})).unwrap_err();
        assert!(e.contains("into"), "{e}");
        // Into the last, past the second, which becomes the first: made there, not in it.
        run(&mut s, "phase", json!({"name": "Existing", "delete": true, "into": "New Construction"}));
        assert_eq!(s.model.phases, ["Demolition", "New Construction"]);
        assert_eq!(params(&s, walls[0]), json!({"Phase Created": "New Construction"}));
        assert_eq!(params(&s, walls[1]), json!({"Phase Created": "Demolition"}), "what was made in the second still was");
        // A project with nothing in its first phase lets it go.
        let mut t = Session::new();
        run(&mut t, "phase", json!({"name": "Existing", "delete": true}));
        assert_eq!(t.model.phases, ["Demolition", "New Construction"]);
    }

    #[test]
    fn a_schedule_says_the_phase_a_door_follows_its_wall_to() {
        let mut s = Session::new();
        let walls = house(&mut s);
        run(&mut s, "door", json!({"at": [2000, 0]}));
        run(
            &mut s,
            "modify",
            json!({"id": walls[0], "params": {"Phase Created": "New Construction", "Phase Demolished": "New Construction"}}),
        );
        let r =
            run(&mut s, "schedule", json!({"name": "Door phases", "category": "doors", "fields": ["Phase Created", "Phase Demolished"]}));
        assert_eq!(r["rows"][0], json!(["New Construction", "New Construction"]));
    }

    #[test]
    fn schedules_sort_and_group_a_phase_field_in_the_projects_order_not_by_its_name() {
        let mut s = Session::new();
        let walls = house(&mut s);
        // Existing, Demolition, New Construction: not the order the names sort in.
        let held = [
            (walls[0], json!({"Phase Demolished": "New Construction"})),
            (walls[1], json!({"Phase Created": "Demolition"})),
            (walls[2], json!({"Phase Created": "New Construction"})),
            (walls[3], json!({"Phase Demolished": "Demolition"})),
        ];
        for (id, params) in held {
            run(&mut s, "modify", json!({"id": id, "params": params}));
        }
        // The walls in the order a schedule sorted by `field` lists them; the ones that tie keep their order.
        let order = |s: &mut Session, field: &str, descending: bool| -> Vec<u64> {
            let sort = json!([{"field": field, "descending": descending}]);
            let r = run(s, "schedule", json!({"name": "Phases", "category": "walls", "fields": ["Id"], "sort": sort}));
            r["rows"].as_array().unwrap().iter().map(|row| row[0].as_f64().unwrap() as u64).collect()
        };
        let w = &walls;
        assert_eq!(order(&mut s, "Phase Created", false), [w[0], w[3], w[1], w[2]], "no phase is the first");
        assert_eq!(order(&mut s, "Phase Created", true), [w[2], w[1], w[0], w[3]]);
        assert_eq!(order(&mut s, "Phase Demolished", false), [w[3], w[0], w[1], w[2]], "none after every phase");
        assert_eq!(order(&mut s, "Phase Demolished", true), [w[1], w[2], w[0], w[3]]);
        // Grouped, a row for each phase, in its order.
        let by = |s: &mut Session, field: &str, descending: bool| {
            let sort = json!([{"field": field, "descending": descending}]);
            let fields = json!([field, "Count"]);
            run(s, "schedule", json!({"name": field, "category": "walls", "fields": fields, "sort": sort, "grouped": true}))["rows"].clone()
        };
        assert_eq!(by(&mut s, "Phase Created", false), json!([["Existing", 2.0], ["Demolition", 1.0], ["New Construction", 1.0]]));
        assert_eq!(by(&mut s, "Phase Demolished", true), json!([[null, 2.0], ["New Construction", 1.0], ["Demolition", 1.0]]));
        // A door with no phase of its own sorts where its wall's phase puts it.
        run(&mut s, "door", json!({"at": [2000, 0]}));
        run(&mut s, "door", json!({"at": [8000, 3000]}));
        let fields = json!(["Wall", "Phase Created"]);
        let r = run(&mut s, "schedule", json!({"name": "Doors", "category": "doors", "fields": fields, "sort": ["Phase Created"]}));
        assert_eq!(r["rows"], json!([[w[0] as f64, "Existing"], [w[1] as f64, "Demolition"]]));
        // Levels hold no phases: a calculated field of that name there sorts as the numbers it comes to.
        let fields = json!(["Name", {"name": "Phase Created", "formula": "Elevation", "kind": "length"}]);
        let sort = json!([{"field": "Phase Created", "descending": true}]);
        let r = run(&mut s, "schedule", json!({"name": "Heights", "category": "levels", "fields": fields, "sort": sort}));
        assert_eq!(r["rows"], json!([["Level 2", 3000.0], ["Level 1", 0.0]]));
    }

    #[test]
    fn a_view_or_a_template_that_chose_among_a_set_stops_when_the_set_goes() {
        let mut s = Session::new();
        house(&mut s);
        run(&mut s, "option", json!({"set": "Facade", "options": ["Brick", "Glass"]}));
        run(&mut s, "graphics", json!({"view": 100000, "options": {"Facade": "Glass"}}));
        run(&mut s, "template", json!({"name": "T", "from": 100000}));
        run(&mut s, "option", json!({"set": "Facade", "accept": true}));
        let Some(Element::Level(l)) = s.model.elements.get(100000) else { panic!("level") };
        assert!(l.graphics.options.is_empty());
        assert!(s.model.view_templates["T"].graphics.options.is_empty());
    }

    #[test]
    fn what_a_session_makes_leaves_out_a_phase_or_an_option_the_project_no_longer_has() {
        let mut s = Session::new();
        house(&mut s);
        run(&mut s, "phase", json!({"name": "Interim", "before": "New Construction"}));
        run(&mut s, "option", json!({"set": "Facade", "options": ["Brick", "Glass"]}));
        run(&mut s, "phase", json!({"now": "Interim"}));
        run(&mut s, "option", json!({"now": "Facade: Glass"}));
        // Undone, the set and the phase are gone, and the session still names them.
        run(&mut s, "undo", json!({}));
        run(&mut s, "undo", json!({}));
        assert!(s.model.option_sets.is_empty() && s.model.phases.len() == 3);
        let made = run(&mut s, "wall", json!({"points": [[0, 7000], [3000, 7000]]}))["ids"][0].as_u64().unwrap();
        assert_eq!(params(&s, made), Value::Null, "made with no phase and no option, not with names the project hasn't");
    }

    #[test]
    fn a_split_wall_keeps_the_phase_and_the_option_of_the_wall_it_came_from() {
        let mut s = Session::new();
        let walls = house(&mut s);
        run(&mut s, "option", json!({"set": "Facade", "options": ["Brick", "Glass"]}));
        // The first wall holds an option and no phase, the second a phase and no option: its halves hold the same, not the session's.
        run(&mut s, "modify", json!({"id": walls[0], "params": {"Design Option": "Facade: Glass"}}));
        run(&mut s, "modify", json!({"id": walls[1], "params": {"Phase Created": "Existing"}}));
        run(&mut s, "phase", json!({"now": "New Construction"}));
        run(&mut s, "option", json!({"now": "Facade: Brick"}));
        let both = [
            (walls[0], [3000, 0], json!({"Design Option": "Facade: Glass"})),
            (walls[1], [8000, 2000], json!({"Phase Created": "Existing"})),
        ];
        for (wall, at, held) in both {
            let r = run(&mut s, "split", json!({"id": wall, "at": at}));
            let halves: Vec<u64> = r["ids"].as_array().unwrap().iter().filter_map(Value::as_u64).collect();
            assert_eq!(halves.len(), 2, "{r}");
            for h in halves {
                assert_eq!(params(&s, h), held, "a half of wall {wall}");
            }
        }
    }

    #[test]
    fn a_refused_phase_or_option_command_leaves_the_session_as_it_was() {
        let mut s = Session::new();
        house(&mut s);
        run(&mut s, "phase", json!({"now": "New Construction"}));
        let e = s.execute("phase", &json!({"name": "New Construction", "rename": "Works", "now": "Nowhere"})).unwrap_err();
        assert!(e.contains("Nowhere"), "{e}");
        assert_eq!(s.phase.as_deref(), Some("New Construction"), "the rename was undone, and so was what it did to the session");
        assert_eq!(s.model.phases, ["Existing", "Demolition", "New Construction"]);
        run(&mut s, "option", json!({"set": "S", "options": ["a", "b"]}));
        run(&mut s, "option", json!({"now": "S: a"}));
        let e = s.execute("option", &json!({"set": "S", "rename": "T", "now": "Nowhere: x"})).unwrap_err();
        assert!(e.contains("Nowhere"), "{e}");
        assert_eq!(s.option.as_deref(), Some("S: a"));
        assert!(s.model.option_sets.contains_key("S"));
    }

    #[test]
    fn a_copy_made_in_a_phase_is_new_in_it_and_what_is_made_with_its_values_given_keeps_them() {
        let mut s = Session::new();
        let walls = house(&mut s);
        run(&mut s, "modify", json!({"id": walls[0], "params": {"Phase Demolished": "New Construction"}}));
        run(&mut s, "phase", json!({"now": "New Construction"}));
        // A copy of what comes down in this phase doesn't come down with it: it is made here.
        let copy = run(&mut s, "copy", json!({"ids": [walls[0]], "by": [0, 2000]}))["ids"][0].as_u64().unwrap();
        assert_eq!(params(&s, copy), json!({"Phase Created": "New Construction"}));
        // So is the copy a mirror or a rotation makes.
        let both = [
            ("mirror", json!({"ids": [walls[0]], "axis": [[0, 3000], [8000, 3000]], "copy": true})),
            ("rotate", json!({"ids": [walls[0]], "about": [0, 0], "angle": 90, "copy": true})),
        ];
        for (id, p) in both {
            let made = run(&mut s, id, p)["ids"][0].as_u64().unwrap();
            assert_eq!(params(&s, made), json!({"Phase Created": "New Construction"}), "{id}");
        }
        // What is made with its phase and its option given keeps them, the first phase named as it was.
        run(&mut s, "option", json!({"set": "S", "options": ["a", "b"]}));
        run(&mut s, "option", json!({"now": "S: a"}));
        let c = run(
            &mut s,
            "component",
            json!({"family": "WC", "at": [1000, 1000], "params": {"Phase Created": "Existing", "Design Option": "S: b"}}),
        )["id"]
            .as_u64()
            .unwrap();
        assert_eq!(params(&s, c), json!({"Phase Created": "Existing", "Design Option": "S: b"}));
        // And what is made with none is made in the session's.
        let d = run(&mut s, "component", json!({"family": "WC", "at": [3000, 1000]}))["id"].as_u64().unwrap();
        assert_eq!(params(&s, d), json!({"Phase Created": "New Construction", "Design Option": "S: a"}));
    }

    #[test]
    fn a_door_made_in_the_first_phase_does_not_follow_a_wall_made_later() {
        let mut s = Session::new();
        let walls = house(&mut s);
        run(&mut s, "modify", json!({"id": walls[0], "params": {"Phase Created": "New Construction"}}));
        run(&mut s, "phase", json!({"now": "Existing"}));
        let door = run(&mut s, "door", json!({"wall": walls[0], "offset": 2000}))["id"].as_u64().unwrap();
        assert_eq!(params(&s, door), json!({"Phase Created": "Existing"}), "named, or it would follow its wall");
    }

    #[test]
    fn combining_phases_clamps_a_doors_demolition_to_where_its_wall_is_made_now() {
        let mut s = Session::new();
        let walls = house(&mut s);
        let door = run(&mut s, "door", json!({"at": [2000, 0]}))["id"].as_u64().unwrap();
        for n in ["X", "Y"] {
            run(&mut s, "phase", json!({"name": n, "before": "New Construction"}));
        }
        run(&mut s, "phase", json!({"name": "Z"}));
        run(&mut s, "modify", json!({"id": walls[0], "params": {"Phase Created": "X"}}));
        run(&mut s, "modify", json!({"id": door, "params": {"Phase Demolished": "Y"}}));
        run(&mut s, "phase", json!({"name": "X", "delete": true, "into": "Z"}));
        assert_eq!(params(&s, door), json!({"Phase Demolished": "Z"}), "it follows its wall, which is made in Z now");
    }

    #[test]
    fn a_door_stays_with_its_wall_when_a_phase_goes_in_before_the_first() {
        let mut s = Session::new();
        let walls = house(&mut s);
        let door = run(&mut s, "door", json!({"at": [2000, 0]}))["id"].as_u64().unwrap();
        run(&mut s, "phase", json!({"name": "Survey", "before": "Existing"}));
        assert_eq!(params(&s, walls[0]), json!({"Phase Created": "Existing"}));
        assert_eq!(params(&s, door), Value::Null, "it still follows its wall");
        run(&mut s, "modify", json!({"id": walls[0], "params": {"Phase Created": "New Construction"}}));
        run(&mut s, "graphics", json!({"view": 100000, "phase": "Existing"}));
        let d = plan(&s, 100000);
        assert!(owned(&d, walls[0]).is_empty(), "the wall isn't made yet");
        assert_eq!(drawn_near(&d, P2(2000.0, 0.0), 100.0), 0, "and nor is its door: nothing of either is drawn");
    }

    #[test]
    fn a_door_and_its_tag_leave_the_plan_with_the_wall_a_phase_takes_away() {
        let mut s = Session::new();
        let walls = house(&mut s);
        run(&mut s, "door", json!({"at": [2000, 0]}));
        run(&mut s, "window", json!({"at": [8000, 3000]}));
        run(&mut s, "tag", json!({}));
        let (door_at, window_at) = (P2(2000.0, 0.0), P2(8000.0, 3000.0));
        let d = plan(&s, 100000);
        assert!(drawn_near(&d, door_at, 100.0) > 0 && drawn_near(&d, window_at, 100.0) > 0);
        run(&mut s, "modify", json!({"ids": [walls[0], walls[1]], "params": {"Phase Demolished": "New Construction"}}));
        run(&mut s, "graphics", json!({"view": 100000, "phase_filter": "Show Complete"}));
        let d = plan(&s, 100000);
        assert_eq!(drawn_near(&d, door_at, 100.0), 0, "no gap, jambs or tag where the wall was");
        assert_eq!(drawn_near(&d, window_at, 100.0), 0);
    }

    #[test]
    fn filters_and_schedules_that_name_a_phase_or_an_option_follow_its_new_name() {
        let mut s = Session::new();
        let walls = house(&mut s);
        run(&mut s, "modify", json!({"id": walls[1], "params": {"Phase Created": "New Construction"}}));
        run(&mut s, "option", json!({"set": "S", "options": ["a", "b"]}));
        run(&mut s, "modify", json!({"id": walls[2], "params": {"Design Option": "S: b"}}));
        let rule = |field: &str, value: &str| json!({"categories": ["walls"], "rules": [{"field": field, "op": "equals", "value": value}]});
        let mut made = |name: &str, field: &str, value: &str| {
            let mut p = rule(field, value);
            p["name"] = json!(name);
            run(&mut s, "filter", p);
        };
        made("New work", "Phase Created", "New Construction");
        made("In b", "Design Option", "S: b");
        run(
            &mut s,
            "schedule",
            json!({"name": "New walls", "category": "walls", "fields": ["Id"], "filters": [{"field": "Phase Created", "op": "equals", "value": "New Construction"}]}),
        );
        run(&mut s, "phase", json!({"name": "New Construction", "rename": "Works"}));
        run(&mut s, "option", json!({"set": "S", "option": "b", "rename": "beta"}));
        run(&mut s, "option", json!({"set": "S", "rename": "T"}));
        assert_eq!(run(&mut s, "filter", json!({"name": "New work"}))["matches"], json!([walls[1]]));
        assert_eq!(run(&mut s, "filter", json!({"name": "In b"}))["matches"], json!([walls[2]]));
        let rows = run(&mut s, "schedule", json!({"name": "New walls"}))["rows"].as_array().map(Vec::len);
        assert_eq!(rows, Some(1), "the schedule still lists the new wall");
        // Combined into another phase, a rule on it is on that one.
        run(&mut s, "phase", json!({"name": "Works", "delete": true, "into": "Existing"}));
        assert_eq!(run(&mut s, "filter", json!({"name": "New work"}))["matches"].as_array().map(Vec::len), Some(4));
    }

    #[test]
    fn an_option_a_view_chose_can_go_and_the_view_goes_back_to_the_primary() {
        let mut s = Session::new();
        house(&mut s);
        run(&mut s, "option", json!({"set": "S", "options": ["a", "b"]}));
        run(&mut s, "graphics", json!({"view": 100000, "options": {"S": "b"}}));
        run(&mut s, "template", json!({"name": "T", "from": 100000}));
        run(&mut s, "option", json!({"set": "S", "options": ["a"]}));
        let Some(Element::Level(l)) = s.model.elements.get(100000) else { panic!("level") };
        assert!(l.graphics.options.is_empty());
        assert!(s.model.view_templates["T"].graphics.options.is_empty());
    }

    #[test]
    fn a_family_cant_have_an_instance_parameter_a_phase_or_an_option_lives_in() {
        let mut s = Session::new();
        for name in ["Phase Created", "Phase Demolished", "Design Option"] {
            let p = json!({"name": "Box", "parameters": [{"name": name, "instance": true, "value": 100}]});
            let e = s.execute("family", &p).unwrap_err();
            assert!(e.contains(name), "{e}");
        }
        assert!(!s.model.families.contains_key("Box"));
    }

    #[test]
    fn a_file_whose_project_parameter_is_named_like_a_phase_or_an_option_opens_with_it_renamed() {
        let mut s = Session::new();
        let walls = house(&mut s);
        let path = std::env::temp_dir().join(format!("bimcraft-reserved-{}.bimcraft", std::process::id()));
        run(&mut s, "save", json!({"path": path.to_str().unwrap()}));
        // What the version before phases let a project do.
        let mut file: Value = serde_json::from_str(&crate::bimc::read_to_string(&path).unwrap()).unwrap();
        file["parameters"] = json!({"Design Option": {"kind": "text", "categories": ["wall"]}});
        file["elements"][walls[0].to_string()]["params"] = json!({"Design Option": "Brick facade"});
        std::fs::write(&path, file.to_string()).unwrap();
        let mut t = Session::new();
        let r = run(&mut t, "open", json!({"path": path.to_str().unwrap()}));
        let _ = std::fs::remove_file(&path);
        assert_eq!(r["renamed"], json!({"Design Option": "Design Option Parameter"}));
        assert!(t.model.parameters.contains_key("Design Option Parameter") && !t.model.parameters.contains_key("Design Option"));
        assert_eq!(params(&t, walls[0]), json!({"Design Option Parameter": "Brick facade"}), "its value went with it");
    }

    /// A floor whose build-up the project defines phase by phase: concrete existing, ceramic laid over it in the
    /// renovation (the top rises by the finish), then the ceramic demolished back to concrete (the top falls).
    #[test]
    fn a_floors_composition_and_top_are_defined_phase_by_phase() {
        let mut s = Session::new();
        run(&mut s, "phase", json!({"name": "Renovation"}));
        run(&mut s, "phase", json!({"name": "After"}));
        let floor = run(&mut s, "floor", json!({"boundary": [[0, 0], [4000, 0], [4000, 3000], [0, 3000]], "level": "Level 1"}))["id"]
            .as_u64()
            .unwrap();
        let plain = run(&mut s, "floor", json!({"boundary": [[5000, 0], [9000, 0], [9000, 3000], [5000, 3000]], "level": "Level 1"}))["id"]
            .as_u64()
            .unwrap();
        let concrete = json!([{"function": "structure", "material": "Concrete", "thickness": 150}]);
        let ceramic = json!([
            {"function": "finish", "material": "Ceramic tile", "thickness": 15},
            {"function": "structure", "material": "Concrete", "thickness": 150}
        ]);
        run(&mut s, "floor_composition", json!({"id": floor, "phase": "Existing", "layers": concrete, "top_offset": 0}));
        let r = run(&mut s, "floor_composition", json!({"id": floor, "phase": "Renovation", "layers": ceramic, "top_offset": 15}));
        assert_eq!(r["top_offset"], json!(15.0));
        assert_eq!(r["top_offset_inherited"], json!(false));
        run(&mut s, "floor_composition", json!({"id": floor, "phase": "After", "layers": concrete, "top_offset": 0}));

        let floor_of = |s: &Session| match s.model.elements.get(floor) {
            Some(Element::Floor(f)) => f.clone(),
            _ => panic!("floor"),
        };
        let f = floor_of(&s);
        let mats = |s: &Session, f: &crate::model::Floor, phase: &str| {
            s.model.floor_layers_at(f, Some(phase)).iter().map(|l| l.material.clone()).collect::<Vec<_>>()
        };
        assert_eq!(mats(&s, &f, "Existing"), ["Concrete"]);
        assert_eq!(mats(&s, &f, "New Construction"), ["Concrete"], "a phase with no snapshot keeps the one in force");
        assert_eq!(mats(&s, &f, "Renovation"), ["Ceramic tile", "Concrete"]);
        assert_eq!(mats(&s, &f, "After"), ["Concrete"], "the demolished finish is gone");
        let top = |s: &Session, f: &crate::model::Floor, phase: &str| s.model.floor_top_at(f, Some(phase)).z - s.model.elevation(f.level);
        assert_eq!((top(&s, &f, "Existing"), top(&s, &f, "Renovation"), top(&s, &f, "After")), (0.0, 15.0, 0.0));
        assert_eq!(s.model.floor_depth_at(&f, Some("Renovation")), 165.0);
        assert_eq!(s.model.floor_depth_at(&f, Some("After")), 150.0);

        // Editing a later phase leaves the earlier one as it was.
        run(&mut s, "floor_composition", json!({"id": floor, "phase": "After", "layers": ceramic, "top_offset": 20}));
        let f = floor_of(&s);
        assert_eq!(mats(&s, &f, "Renovation"), ["Ceramic tile", "Concrete"]);
        assert_eq!(top(&s, &f, "Renovation"), 15.0);
        run(&mut s, "floor_composition", json!({"id": floor, "phase": "After", "layers": concrete, "top_offset": 0}));

        // A floor with no snapshot is its type's, in every phase.
        let Some(Element::Floor(p)) = s.model.elements.get(plain) else { panic!("floor") };
        assert_eq!(s.model.floor_layers_at(p, Some("Existing")), s.model.type_layers("floor", &p.type_name));
        assert_eq!(s.model.floor_top_at(p, Some("Renovation")).z, s.model.floor_top(p).z);

        // Two 3D views in different phases build different geometry for the same floor: the renovation's
        // top stands 15 mm over the existing one's.
        let top_of = |s: &Session| {
            crate::view3d::solids_cancellable_for_view(&s.model, s.model.default_3d(), &|| false)
                .unwrap()
                .iter()
                .filter(|solid| solid.owner() == floor)
                .flat_map(|solid| solid.corners())
                .map(|p| p[2])
                .fold(f64::NEG_INFINITY, f64::max)
        };
        run(&mut s, "graphics", json!({"view": "{3D}", "phase": "Existing"}));
        let existing_top = top_of(&s);
        run(&mut s, "graphics", json!({"view": "{3D}", "phase": "Renovation"}));
        assert_eq!(top_of(&s) - existing_top, 15.0, "each view builds the floor of its own phase");

        // Renaming a phase carries its snapshots; deleting one into another moves them.
        run(&mut s, "phase", json!({"name": "Renovation", "rename": "Refurbishment"}));
        let f = floor_of(&s);
        assert!(f.compositions.iter().any(|c| c.phase == "Refurbishment" && c.top_offset == Some(15.0)));
        assert!(!f.compositions.iter().any(|c| c.phase == "Renovation"));

        // Saved and read back, the snapshots and their tops stand.
        let path = std::env::temp_dir().join(format!("bimcraft-floor-phase-{}.bimcraft", std::process::id()));
        run(&mut s, "save", json!({"path": path.to_str().unwrap()}));
        let mut t = Session::new();
        run(&mut t, "open", json!({"path": path.to_str().unwrap()}));
        let _ = std::fs::remove_file(&path);
        let Some(Element::Floor(back)) = t.model.elements.get(floor) else { panic!("floor") };
        assert_eq!(back.compositions, floor_of(&s).compositions);
        assert_eq!(t.model.floor_top_at(back, Some("Refurbishment")).z - t.model.elevation(back.level), 15.0);
    }

    #[test]
    fn a_generic_floor_seeds_its_implicit_structure_and_applying_it_unchanged_writes_no_snapshot() {
        let mut s = Session::new();
        assert_eq!(s.model.phases, ["Existing", "Demolition", "New Construction"], "a new project starts with Demolition");
        let floor = run(&mut s, "floor", json!({"boundary": [[0, 0], [4000, 0], [4000, 3000], [0, 3000]], "level": "Level 1"}))["id"]
            .as_u64()
            .unwrap();
        let Some(Element::Floor(f)) = s.model.elements.get(floor) else { panic!("floor") };
        let floor_type = &s.model.types.floor[&f.type_name];
        assert!(floor_type.layers.is_empty() && floor_type.thickness == 200.0, "Generic - 200mm holds only its thickness");
        let seeded = f.seeded_layers(&s.model.phases, "Existing", floor_type);
        assert_eq!(seeded.len(), 1, "the editor opens on the implicit structure, not on nothing");
        assert_eq!((seeded[0].thickness, seeded[0].material.as_str()), (200.0, ""));
        // Applying the seed unchanged, and adding a finish over it, keep the structure.
        let layers = json!([{"function": "structure", "material": "", "thickness": 200}]);
        run(&mut s, "floor_composition", json!({"id": floor, "phase": "Existing", "layers": layers, "top_offset": null}));
        let Some(Element::Floor(f)) = s.model.elements.get(floor) else { panic!("floor") };
        assert!(f.compositions.is_empty(), "unchanged, it keeps inheriting its type");
        let layers = json!([
            {"function": "finish", "material": "Ceramic tile", "thickness": 10},
            {"function": "structure", "material": "", "thickness": 200}
        ]);
        run(&mut s, "floor_composition", json!({"id": floor, "phase": "New Construction", "layers": layers, "top_offset": 10}));
        let Some(Element::Floor(f)) = s.model.elements.get(floor) else { panic!("floor") };
        assert_eq!(f.compositions.len(), 1);
        assert_eq!(f.compositions[0].layers.iter().map(|l| l.thickness).sum::<f64>(), 210.0, "the floor below stands");
    }

    /// A ceiling whose build-up the project defines phase by phase: plaster existing, a timber
    /// lining added under it in the renovation (the finished underside drops by the lining, and
    /// the tile grid changes with it), then the lining demolished back to plaster (the underside
    /// rises). The mirror of a floor, anchored on the underside.
    #[test]
    fn a_ceilings_composition_underside_and_grid_are_defined_phase_by_phase() {
        let mut s = Session::new();
        run(&mut s, "phase", json!({"name": "Renovation"}));
        run(&mut s, "phase", json!({"name": "After"}));
        let ceiling = run(&mut s, "ceiling", json!({"boundary": [[0, 0], [4000, 0], [4000, 3000], [0, 3000]], "level": "Level 1"}))["id"]
            .as_u64()
            .unwrap();
        let plain =
            run(&mut s, "ceiling", json!({"boundary": [[5000, 0], [9000, 0], [9000, 3000], [5000, 3000]], "level": "Level 1"}))["id"]
                .as_u64()
                .unwrap();
        let plaster = json!([
            {"function": "structure", "material": "Concrete", "thickness": 150},
            {"function": "finish", "material": "Plaster", "thickness": 15}
        ]);
        let lined = json!([
            {"function": "structure", "material": "Concrete", "thickness": 150},
            {"function": "finish", "material": "Plaster", "thickness": 15},
            {"function": "finish", "material": "Timber lining", "thickness": 20}
        ]);
        run(
            &mut s,
            "ceiling_composition",
            json!({"id": ceiling, "phase": "Existing", "layers": plaster, "bottom_offset": 2600, "grid": 600}),
        );
        let r = run(
            &mut s,
            "ceiling_composition",
            json!({"id": ceiling, "phase": "Renovation", "layers": lined, "bottom_offset": 2580, "grid": 300}),
        );
        assert_eq!(r["bottom_offset"], json!(2580.0));
        assert_eq!(r["bottom_offset_inherited"], json!(false));
        assert_eq!(r["grid"], json!(300.0));
        run(&mut s, "ceiling_composition", json!({"id": ceiling, "phase": "After", "layers": plaster, "bottom_offset": 2600, "grid": 600}));

        let ceiling_of = |s: &Session| match s.model.elements.get(ceiling) {
            Some(Element::Ceiling(c)) => c.clone(),
            _ => panic!("ceiling"),
        };
        let c = ceiling_of(&s);
        let mats = |s: &Session, c: &crate::model::Ceiling, phase: &str| {
            s.model.ceiling_layers_at(c, Some(phase)).iter().map(|l| l.material.clone()).collect::<Vec<_>>()
        };
        assert_eq!(mats(&s, &c, "Existing"), ["Concrete", "Plaster"]);
        assert_eq!(mats(&s, &c, "New Construction"), ["Concrete", "Plaster"], "a phase with no snapshot keeps the one in force");
        assert_eq!(mats(&s, &c, "Renovation"), ["Concrete", "Plaster", "Timber lining"]);
        assert_eq!(mats(&s, &c, "After"), ["Concrete", "Plaster"], "the demolished lining is gone");
        let under = |s: &Session, c: &crate::model::Ceiling, phase: &str| s.model.ceiling_bottom_offset_at(c, Some(phase));
        assert_eq!((under(&s, &c, "Existing"), under(&s, &c, "Renovation"), under(&s, &c, "After")), (2600.0, 2580.0, 2600.0));
        assert_eq!(s.model.ceiling_depth_at(&c, Some("Renovation")), 185.0);
        assert_eq!(s.model.ceiling_depth_at(&c, Some("After")), 165.0);
        assert_eq!(s.model.ceiling_grid_at(&c, Some("Existing")), 600.0);
        assert_eq!(s.model.ceiling_grid_at(&c, Some("Renovation")), 300.0, "each phase tiles its own way");

        // A ceiling with no snapshot is its type's, in every phase.
        let Some(Element::Ceiling(p)) = s.model.elements.get(plain) else { panic!("ceiling") };
        assert_eq!(s.model.ceiling_layers_at(p, Some("Existing")), s.model.type_layers("ceiling", &p.type_name));
        assert_eq!(s.model.ceiling_bottom_offset_at(p, Some("Renovation")), p.offset);
        assert_eq!(s.model.ceiling_grid_at(p, Some("Renovation")), s.model.types.ceiling[&p.type_name].grid);

        // Two 3D views in different phases build different geometry for the same ceiling: the
        // renovation's underside stands 20 mm under the existing one's.
        let under_of = |s: &Session| {
            crate::view3d::solids_cancellable_for_view(&s.model, s.model.default_3d(), &|| false)
                .unwrap()
                .iter()
                .filter(|solid| solid.owner() == ceiling)
                .flat_map(|solid| solid.corners())
                .map(|p| p[2])
                .fold(f64::INFINITY, f64::min)
        };
        run(&mut s, "graphics", json!({"view": "{3D}", "phase": "Existing"}));
        let existing_under = under_of(&s);
        run(&mut s, "graphics", json!({"view": "{3D}", "phase": "Renovation"}));
        assert_eq!(existing_under - under_of(&s), 20.0, "each view builds the ceiling of its own phase");

        // Renaming a phase carries its snapshots.
        run(&mut s, "phase", json!({"name": "Renovation", "rename": "Refurbishment"}));
        let c = ceiling_of(&s);
        assert!(c.compositions.iter().any(|x| x.phase == "Refurbishment" && x.bottom_offset == Some(2580.0) && x.grid == Some(300.0)));
        assert!(!c.compositions.iter().any(|x| x.phase == "Renovation"));

        // Saved and read back, the snapshots stand.
        let path = std::env::temp_dir().join(format!("bimcraft-ceiling-phase-{}.bimcraft", std::process::id()));
        run(&mut s, "save", json!({"path": path.to_str().unwrap()}));
        let mut t = Session::new();
        run(&mut t, "open", json!({"path": path.to_str().unwrap()}));
        let _ = std::fs::remove_file(&path);
        let Some(Element::Ceiling(back)) = t.model.elements.get(ceiling) else { panic!("ceiling") };
        assert_eq!(back.compositions, ceiling_of(&s).compositions);
        assert_eq!(t.model.ceiling_bottom_offset_at(back, Some("Refurbishment")), 2580.0);
    }

    /// Demolition of a ceiling layer is explicit, as a floor's: in the Demolition phase the
    /// lining stays in the build-up marked demolished, its underside where it was, and the New
    /// Construction composition no longer carries it.
    #[test]
    fn a_ceiling_layer_marked_demolished_is_gone_from_the_next_phase() {
        let mut s = Session::new();
        let ceiling = run(&mut s, "ceiling", json!({"boundary": [[0, 0], [4000, 0], [4000, 3000], [0, 3000]], "level": "Level 1"}))["id"]
            .as_u64()
            .unwrap();
        let lined = json!([
            {"function": "structure", "material": "Concrete", "thickness": 150},
            {"function": "finish", "material": "Timber lining", "thickness": 20, "demolished": true}
        ]);
        run(&mut s, "ceiling_composition", json!({"id": ceiling, "phase": "Demolition", "layers": lined, "bottom_offset": 2580}));
        let plaster = json!([
            {"function": "structure", "material": "Concrete", "thickness": 150},
            {"function": "finish", "material": "Plaster", "thickness": 15}
        ]);
        run(&mut s, "ceiling_composition", json!({"id": ceiling, "phase": "New Construction", "layers": plaster, "bottom_offset": 2600}));
        let Some(Element::Ceiling(c)) = s.model.elements.get(ceiling) else { panic!("ceiling") };
        let gone = s.model.ceiling_demolished_layers_at(c, Some("Demolition"));
        assert_eq!(gone.len(), 1);
        assert_eq!((gone[0].0.material.as_str(), gone[0].1), ("Timber lining", 2580.0), "measured up from its underside");
        assert!(s.model.ceiling_demolished_layers_at(c, Some("New Construction")).is_empty());
        assert_eq!(s.model.ceiling_layers_at(c, Some("New Construction")).len(), 2);
    }

    /// Replacing a ceiling whole, as a gypsum ceiling for a timber one: its only layer, the
    /// structure, is marked demolished in Demolition and a timber structure stands in New
    /// Construction. The timber ceiling is there in the new phase — also when the ceiling
    /// itself was marked demolished in Demolition on the way, as the element's own phasing
    /// says in the properties while the replacement is being configured: a composition
    /// standing after that phase is the ceiling standing there, so the element's demolition
    /// no longer holds. With no snapshot after Demolition, the demolished ceiling has no
    /// geometry in New Construction at all — it does not show there as pre-existing in
    /// plan, ceiling plan, section or 3D — and the new structure is created while
    /// configuring that phase from a view where the original ceiling is visible, with
    /// the same geometry and no new ceiling drawn. A floor configured the same way
    /// stands its new structure.
    #[test]
    fn a_demolished_ceiling_structure_is_replaced_by_the_next_phases() {
        let mut s = Session::new();
        let ceiling = run(
            &mut s,
            "ceiling",
            json!({"boundary": [[0, 0], [4000, 0], [4000, 3000], [0, 3000]], "level": "Level 1", "type": "Tile 600 x 600"}),
        )["id"]
            .as_u64()
            .unwrap();
        let gypsum = json!([{"function": "structure", "material": "Gypsum board", "thickness": 20, "demolished": true}]);
        // The element itself marked demolished in Demolition too, as the Demolish tool in
        // the demolition view left it: marking the whole build-up demolished there is the
        // replacement being configured, so the element's own mark no longer holds it down
        // once the new structure stands in a later phase.
        run(&mut s, "modify", json!({"id": ceiling, "params": {"Phase Demolished": "Demolition"}}));
        run(&mut s, "ceiling_composition", json!({"id": ceiling, "phase": "Demolition", "layers": gypsum}));
        let Some(Element::Ceiling(c)) = s.model.elements.get(ceiling) else { panic!("ceiling") };
        assert!(!c.params.contains_key("Phase Demolished"), "the layer marks carry the demolition: {:?}", c.params);
        assert!(
            !s.model.warnings().iter().any(|w| w.contains("marks every layer demolished")),
            "a ceiling build-up demolished whole is a replacement, not a warning"
        );
        // No snapshot after Demolition yet: nothing of the gypsum ceiling stands in New
        // Construction, and the editor's list there is empty — the demolished layer is not
        // in it, and no replacement is seeded in for the designer to create.
        assert!(s.model.ceiling_layers_at(c, Some("New Construction")).is_empty(), "demolished and not replaced: gone");
        assert_eq!(s.model.ceiling_depth_at(c, Some("New Construction")), 0.0);
        assert!(s.model.ceiling_demolished_layers_at(c, Some("New Construction")).is_empty());
        let ty = s.model.types.ceiling[&c.type_name].clone();
        assert!(c.seeded_layers(&s.model.phases, "New Construction", &ty).is_empty(), "an empty list to create the new structure in");
        // And no geometry of it stands in New Construction either: a ceiling marked
        // demolished does not show there as pre-existing, in plan, ceiling plan, section
        // or 3D, until the designer creates the new structure. It stands in Existing and
        // in Demolition, where it is visible and its composition for every phase can be
        // configured from there.
        assert!(!s.model.ceiling_prisms_at(c, Some("Existing")).is_empty());
        assert!(!s.model.ceiling_prisms_at(c, Some("Demolition")).is_empty(), "demolished work still shows in its phase");
        assert!(s.model.ceiling_prisms_at(c, Some("New Construction")).is_empty(), "nothing stands in the next phase");
        assert!(s.model.ceiling_under_at(c, P2(2000.0, 1500.0), Some("New Construction")).is_none());
        let solids_in = |s: &Session, phase: &str| {
            let mut s = s.clone();
            run(&mut s, "graphics", json!({"view": "{3D}", "phase": phase}));
            crate::view3d::solids_cancellable_for_view(&s.model, s.model.default_3d(), &|| false)
                .unwrap()
                .iter()
                .any(|solid| solid.owner() == ceiling)
        };
        assert!(solids_in(&s, "Existing") && solids_in(&s, "Demolition"));
        assert!(!solids_in(&s, "New Construction"), "no solid of the demolished ceiling in the new phase");
        let ceiling_plan_in = |s: &Session, phase: &str| {
            let mut s = s.clone();
            run(&mut s, "graphics", json!({"view": 100000, "phase": phase}));
            crate::render::ceiling_plan(&s.model, 100000, 800, 600).owners.contains(&Some(ceiling))
        };
        assert!(ceiling_plan_in(&s, "Existing"), "visible where the original ceiling stands");
        assert!(!ceiling_plan_in(&s, "New Construction"), "not drawn as pre-existing in the ceiling plan");
        let section = run(&mut s, "section", json!({"start": [-1000, 1500], "end": [5000, 1500]}))["id"].as_u64().unwrap();
        let section_in = |s: &Session, phase: &str| {
            let mut s = s.clone();
            run(&mut s, "graphics", json!({"view": section, "phase": phase}));
            let view = crate::render::section_fit(&s.model, section, 800, 600);
            !owned(&crate::render::section(&s.model, section, view), ceiling).is_empty()
        };
        assert!(section_in(&s, "Existing"));
        assert!(!section_in(&s, "New Construction"), "not cut in a section of the new phase");
        // The designer creates the timber structure in New Construction while configuring
        // it, and the same ceiling stands there again.
        let timber = json!([{"function": "structure", "material": "Timber", "thickness": 25}]);
        run(&mut s, "ceiling_composition", json!({"id": ceiling, "phase": "New Construction", "layers": timber}));
        let Some(Element::Ceiling(c)) = s.model.elements.get(ceiling) else { panic!("ceiling") };
        let layers = s.model.ceiling_layers_at(c, Some("New Construction"));
        assert_eq!(layers.iter().map(|l| l.material.as_str()).collect::<Vec<_>>(), ["Timber"], "the timber ceiling stands");
        assert_eq!(s.model.ceiling_depth_at(c, Some("New Construction")), 25.0);
        assert!(
            !c.params.contains_key("Phase Demolished"),
            "a composition standing after the demolition phase stands the ceiling there: {:?}",
            c.params
        );
        // And its geometry is built in a New Construction view.
        run(&mut s, "graphics", json!({"view": "{3D}", "phase": "New Construction"}));
        let solids = crate::view3d::solids_cancellable_for_view(&s.model, s.model.default_3d(), &|| false).unwrap();
        assert!(solids.iter().any(|solid| solid.owner() == ceiling), "the timber ceiling is drawn in the new phase");
        assert!(ceiling_plan_in(&s, "New Construction"), "and in its ceiling plan, same geometry, new material");
        assert!(section_in(&s, "New Construction"), "and cut in its section");

        // The floor in the same scenario: structure demolished in Demolition, a new structure
        // standing in New Construction.
        let floor = run(&mut s, "floor", json!({"boundary": [[5000, 0], [9000, 0], [9000, 3000], [5000, 3000]], "level": "Level 1"}))["id"]
            .as_u64()
            .unwrap();
        run(&mut s, "floor_composition", json!({"id": floor, "phase": "Demolition", "layers": gypsum}));
        run(&mut s, "floor_composition", json!({"id": floor, "phase": "New Construction", "layers": timber}));
        let Some(Element::Floor(f)) = s.model.elements.get(floor) else { panic!("floor") };
        assert_eq!(
            s.model.floor_layers_at(f, Some("New Construction")).iter().map(|l| l.material.as_str()).collect::<Vec<_>>(),
            ["Timber"],
            "the floor's new structure stands the same way"
        );
    }

    /// Configuring the phases in one sitting: marking the structure demolished in
    /// Demolition and moving on to New Construction, before anything is applied, seeds
    /// an empty list there — the demolished layer is not in it and no implicit
    /// structure is seeded in its place. The paths that must not break seed as before:
    /// no snapshot at all, the type's implicit structure; a build-up standing in an
    /// earlier phase, those layers.
    #[test]
    fn a_ceiling_being_configured_seeds_the_next_phase_from_the_edits_in_hand() {
        use crate::model::{CeilingComposition, Function, Layer};

        let mut s = Session::new();
        let ceiling = run(
            &mut s,
            "ceiling",
            json!({"boundary": [[0, 0], [4000, 0], [4000, 3000], [0, 3000]], "level": "Level 1", "type": "Tile 600 x 600"}),
        )["id"]
            .as_u64()
            .unwrap();
        let Some(Element::Ceiling(c)) = s.model.elements.get(ceiling) else { panic!("ceiling") };
        let ty = &s.model.types.ceiling[&c.type_name];
        // No snapshot: the factory type holds only its thickness, seeded as Edit Type
        // shows it, one structure layer of no material.
        let seeded = c.seeded_layers(&s.model.phases, "New Construction", ty);
        assert_eq!(seeded.len(), 1, "seeded from the type: {seeded:?}");
        assert_eq!(seeded[0].function, Function::Structure);
        assert!(seeded[0].material.is_empty() && seeded[0].thickness == ty.thickness);
        // The designer marks that structure demolished in Demolition and moves on,
        // still configuring: New Construction's list is empty, for the new structure
        // to be created in, and Demolition's own list still carries the marked layer.
        let demolished = vec![CeilingComposition {
            phase: "Demolition".into(),
            layers: vec![Layer {
                function: Function::Structure,
                material: "Gypsum board".into(),
                thickness: 20.0,
                demolished: true,
                ..Default::default()
            }],
            bottom_offset: None,
            grid: None,
        }];
        assert!(
            c.seeded_composition_with(&s.model.phases, "New Construction", ty, &demolished).0.is_empty(),
            "an empty list to create the new structure in"
        );
        let own = c.seeded_composition_with(&s.model.phases, "Demolition", ty, &demolished).0;
        assert_eq!(own.len(), 1, "the marked layer stands in its own phase: {own:?}");
        assert!(own[0].demolished);
        // A build-up standing in an earlier phase seeds the next phase with its layers.
        let standing = vec![CeilingComposition {
            phase: "Existing".into(),
            layers: vec![Layer { function: Function::Structure, material: "Gypsum board".into(), thickness: 20.0, ..Default::default() }],
            bottom_offset: None,
            grid: None,
        }];
        let seeded = c.seeded_composition_with(&s.model.phases, "Demolition", ty, &standing).0;
        assert_eq!(seeded.iter().map(|l| l.material.as_str()).collect::<Vec<_>>(), ["Gypsum board"], "standing layers seed on");
    }

    /// There is no right sequence for configuring the phases: a designer may draw,
    /// adjust the existing build-up to get the design right, then mark the demolition
    /// and set the later phases, or visit them in any other order. Every order that
    /// edits Existing's material and marks the structure demolished in Demolition
    /// seeds New Construction's list empty, and Apply writes only the phases edited.
    #[test]
    fn a_ceiling_draft_seeds_the_next_phase_empty_in_any_order_of_configuring() {
        use crate::model::{CeilingComposition, CeilingCompositionDraft, Function, Layer};

        let mut s = Session::new();
        let ceiling = run(
            &mut s,
            "ceiling",
            json!({"boundary": [[0, 0], [4000, 0], [4000, 3000], [0, 3000]], "level": "Level 1", "type": "Tile 600 x 600"}),
        )["id"]
            .as_u64()
            .unwrap();
        let Some(Element::Ceiling(c)) = s.model.elements.get(ceiling) else { panic!("ceiling") };
        let ty = &s.model.types.ceiling[&c.type_name];
        let phases = &s.model.phases;
        // One sitting, driven as the dialog drives it: enter a phase, leave it with
        // the layers as they stand there. `edit` changes the material of the layer
        // standing there; `demolish` marks it; `look` changes nothing.
        let sitting = |steps: &[(&str, &str)]| {
            let mut draft = CeilingCompositionDraft::default();
            let mut shown = Vec::new();
            for (phase, act) in steps {
                let (mut layers, bottom_offset, grid) = draft.enter(c, phases, phase, ty);
                shown = layers.clone();
                match *act {
                    "edit" => layers[0].material = "Gypsum board".into(),
                    "demolish" => layers[0].demolished = true,
                    "create" => {
                        layers =
                            vec![Layer { function: Function::Structure, material: "Timber".into(), thickness: 20.0, ..Default::default() }]
                    }
                    _ => {}
                }
                draft.leave(CeilingComposition { phase: (*phase).into(), layers, bottom_offset, grid });
            }
            (draft, shown)
        };
        // Existing adjusted first, then the demolition marked: the order that failed.
        let (draft, shown) = sitting(&[("Existing", "edit"), ("Demolition", "demolish"), ("New Construction", "look")]);
        assert!(shown.is_empty(), "empty after Existing edited and Demolition marked: {shown:?}");
        assert_eq!(
            draft.edited_in_phase_order(phases).iter().map(|c| c.phase.as_str()).collect::<Vec<_>>(),
            ["Existing", "Demolition"],
            "only the phases edited are written"
        );
        // New Construction looked at first, before anything is edited.
        let (_, shown) =
            sitting(&[("New Construction", "look"), ("Existing", "edit"), ("Demolition", "demolish"), ("New Construction", "look")]);
        assert!(shown.is_empty(), "empty though New Construction was looked at first: {shown:?}");
        // The demolition marked before the existing build-up is adjusted.
        let (_, shown) = sitting(&[("Demolition", "demolish"), ("Existing", "edit"), ("New Construction", "look")]);
        assert!(shown.is_empty(), "empty though the demolition was marked first: {shown:?}");
        // New Construction looked at while the build-up still stands there, then the
        // demolition marked.
        let (_, shown) =
            sitting(&[("Existing", "edit"), ("New Construction", "look"), ("Demolition", "demolish"), ("New Construction", "look")]);
        assert!(shown.is_empty(), "empty though New Construction stood when looked at: {shown:?}");
        // Only the demolition marked, nothing else touched.
        let (draft, shown) = sitting(&[("Demolition", "demolish"), ("New Construction", "look")]);
        assert!(shown.is_empty(), "empty with only the demolition marked: {shown:?}");
        assert_eq!(draft.edited_in_phase_order(phases).len(), 1, "only Demolition is written");
        // A new structure created in New Construction first stands as made, whichever
        // earlier phase is edited afterwards.
        let (draft, shown) =
            sitting(&[("New Construction", "create"), ("Existing", "edit"), ("Demolition", "demolish"), ("New Construction", "look")]);
        assert_eq!(shown.iter().map(|l| l.material.as_str()).collect::<Vec<_>>(), ["Timber"], "the created structure stands");
        assert_eq!(
            draft.edited_in_phase_order(phases).iter().map(|c| c.phase.as_str()).collect::<Vec<_>>(),
            ["Existing", "Demolition", "New Construction"]
        );
    }

    /// A sloped ceiling takes a snapshot like a flat one: its underside drops by the lining
    /// along the slope, and the shape still solves.
    #[test]
    fn a_sloped_ceiling_takes_a_composition_snapshot() {
        let mut s = Session::new();
        let ceiling = run(
            &mut s,
            "ceiling",
            json!({"boundary": [[0, 0], [4000, 0], [4000, 3000], [0, 3000]], "level": "Level 1", "offset": 2600,
                   "slopes": [20, 0, 0, 0]}),
        )["id"]
            .as_u64()
            .unwrap();
        let layers = json!([
            {"function": "structure", "material": "Concrete", "thickness": 150},
            {"function": "finish", "material": "Timber lining", "thickness": 20}
        ]);
        run(&mut s, "ceiling_composition", json!({"id": ceiling, "phase": "New Construction", "layers": layers, "bottom_offset": 2580}));
        let Some(Element::Ceiling(c)) = s.model.elements.get(ceiling) else { panic!("ceiling") };
        assert!(c.sloped());
        assert_eq!(s.model.ceiling_depth_at(c, Some("New Construction")), 170.0);
        assert!(s.model.ceiling_shape_at(c, Some("New Construction")).unwrap().is_some(), "the slope still solves");
        assert_eq!(s.model.ceiling_heights_at(c, Some("New Construction")).0, s.model.elevation(c.level) + 2580.0);
    }

    #[test]
    fn a_file_that_leaves_its_phases_out_opens_with_the_two_it_was_saved_with() {
        // A file saved before Demolition joined the seed, with no phases field at all:
        // the two it was saved with, none inserted into an existing project.
        let s = Session::new();
        let mut file: serde_json::Value = serde_json::from_str(&s.model.to_json().unwrap()).unwrap();
        assert!(file.as_object_mut().unwrap().remove("phases").is_some(), "a new project writes its phases");
        let (back, _) = crate::model::Model::read(&file.to_string()).unwrap();
        assert_eq!(back.phases, ["Existing", "New Construction"], "none inserted into an existing project");
    }

    /// Demolition of a floor layer is explicit: in the Demolition phase the finish stays in
    /// the build-up marked demolished, and the demolition plan marks it red, as a demolished
    /// element; the New Construction composition no longer carries it and nothing is marked.
    /// A layer only added over an existing floor needs no mark and no intermediate phase.
    #[test]
    fn a_floor_layer_marked_demolished_is_shown_red_in_that_phase_only() {
        let mut s = Session::new();
        let floor = run(&mut s, "floor", json!({"boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "level": "Level 1"}))["id"]
            .as_u64()
            .unwrap();
        let ceramic = json!([
            {"function": "finish", "material": "Ceramic tile", "thickness": 15},
            {"function": "structure", "material": "Concrete", "thickness": 185}
        ]);
        let marked_ceramic = json!([
            {"function": "finish", "material": "Ceramic tile", "thickness": 15, "demolished": true},
            {"function": "structure", "material": "Concrete", "thickness": 185}
        ]);
        // The real case this was debugged from: a 10 mm brick finish over 200 mm of
        // concrete, top inherited, in a section filtered Show Previous + New.
        let bricks = json!([
            {"function": "finish", "material": "Brick", "thickness": 10},
            {"function": "structure", "material": "Concrete", "thickness": 200}
        ]);
        run(&mut s, "floor_composition", json!({"id": floor, "phase": "Existing", "layers": ceramic, "top_offset": 0}));
        run(&mut s, "floor_composition", json!({"id": floor, "phase": "Demolition", "layers": marked_ceramic, "top_offset": 0}));
        run(&mut s, "floor_composition", json!({"id": floor, "phase": "New Construction", "layers": bricks}));
        let red = Rgb(200, 40, 30);
        let marked = |s: &Session| lines(&plan(s, 100000), floor).iter().any(|l| l.1 == red && l.2.is_some());
        run(&mut s, "graphics", json!({"view": 100000, "phase": "Existing", "phase_filter": "Show Previous + Demolished"}));
        assert!(!marked(&s), "the existing plan shows the finish standing");
        run(&mut s, "graphics", json!({"view": 100000, "phase": "Demolition"}));
        assert!(marked(&s), "the demolition plan marks the layer marked demolished");
        // The mark covers the floor's face, not only its outline: in a real plan the outline
        // lies under the walls round the floor and reads as nothing.
        let wash = Rgb(241, 201, 198);
        assert!(
            owned(&plan(&s, 100000), floor).iter().any(|p| matches!(p, crate::render::Prim::Fill { color, .. } if *color == wash)),
            "the demolition plan washes the floor's face in the demolished colour"
        );
        // In 3D only the marked layer takes the demolished override, as a solid at its own
        // thickness and level over the rest of the floor standing: the ceramic's triangles
        // (the top 15 mm) are red and seen through, the concrete's below are neither. The
        // floor itself is not painted as demolished work.
        let look = crate::graphics::Look::of(&s.model, 100000);
        assert_ne!(look.edge(floor, PAPER), red, "the floor itself is not demolished work");
        run(&mut s, "graphics", json!({"view": "{3D}", "phase": "Demolition", "phase_filter": "Show Previous + Demolished"}));
        let scene = crate::view3d::Scene::new_for_view(&s.model, s.model.default_3d());
        let look = crate::graphics::Look::of_3d(&s.model);
        let facets: Vec<_> = scene.facets(&look).filter(|f| f.owner == floor).collect();
        let top = facets.iter().map(|f| f.corners.iter().map(|q| q[2]).fold(f64::NEG_INFINITY, f64::max)).fold(f64::NEG_INFINITY, f64::max);
        let red_facets: Vec<_> = facets.iter().filter(|f| f.color == red).collect();
        assert!(!red_facets.is_empty(), "the marked layer is red in 3D");
        assert!(
            red_facets.iter().all(|f| f.corners.iter().all(|q| q[2] >= top - 15.0 - 1e-6)),
            "only the marked layer is red, not the whole floor: {:?}",
            red_facets.iter().flat_map(|f| f.corners.map(|q| q[2])).collect::<Vec<_>>()
        );
        assert!(
            facets.iter().any(|f| f.color != red && f.corners.iter().any(|q| q[2] < top - 15.0 - 1e-6)),
            "the concrete below stands unmarked"
        );
        run(&mut s, "graphics", json!({"view": 100000, "phase": "New Construction"}));
        assert!(!marked(&s), "after the demolition nothing is marked");

        // Bricks laid in New Construction: a section of that phase cuts them with the floor,
        // a layer interface standing between the bricks and the concrete.
        let section = run(&mut s, "section", json!({"start": [-1000, 3000], "end": [9000, 3000]}))["id"].as_u64().unwrap();
        run(&mut s, "graphics", json!({"view": section, "phase": "New Construction", "phase_filter": "Show Previous + New"}));
        let view = crate::render::section_fit(&s.model, section, 1200, 800);
        let d = crate::render::section(&s.model, section, view);
        let heights: std::collections::BTreeSet<i64> = d
            .paint_prims()
            .filter(|(i, _)| d.owners[*i] == Some(floor))
            .flat_map(|(_, p)| match p {
                crate::render::Prim::Line { pts, .. } => pts.iter().map(|q| (q.1 * 10.0).round() as i64).collect::<Vec<_>>(),
                _ => Vec::new(),
            })
            .collect();
        assert!(heights.len() >= 3, "the cut floor stands at its top, the bricks' underside and its bottom: {heights:?}");

        // Addition only: a new layer over an existing floor, no demolition anywhere. The new
        // phase's snapshot just carries the extra layer; nothing is marked in any phase, and
        // a section of the new phase cuts the added layer with the floor.
        let added =
            run(&mut s, "floor", json!({"boundary": [[10000, 0], [18000, 0], [18000, 6000], [10000, 6000]], "level": "Level 1"}))["id"]
                .as_u64()
                .unwrap();
        let concrete = json!([{"function": "structure", "material": "Concrete", "thickness": 185}]);
        run(&mut s, "floor_composition", json!({"id": added, "phase": "Existing", "layers": concrete, "top_offset": 0}));
        run(&mut s, "floor_composition", json!({"id": added, "phase": "New Construction", "layers": ceramic, "top_offset": 15}));
        for phase in ["Existing", "Demolition", "New Construction"] {
            run(&mut s, "graphics", json!({"view": 100000, "phase": phase}));
            assert!(!lines(&plan(&s, 100000), added).iter().any(|l| l.1 == red), "an added layer is never marked demolished ({phase})");
        }
        let section = run(&mut s, "section", json!({"start": [9000, 3000], "end": [19000, 3000]}))["id"].as_u64().unwrap();
        run(&mut s, "graphics", json!({"view": section, "phase": "New Construction", "phase_filter": "Show Complete"}));
        let view = crate::render::section_fit(&s.model, section, 1200, 800);
        let d = crate::render::section(&s.model, section, view);
        let heights: std::collections::BTreeSet<i64> = d
            .paint_prims()
            .filter(|(i, _)| d.owners[*i] == Some(added))
            .flat_map(|(_, p)| match p {
                crate::render::Prim::Line { pts, .. } => pts.iter().map(|q| (q.1 * 10.0).round() as i64).collect::<Vec<_>>(),
                _ => Vec::new(),
            })
            .collect();
        assert!(heights.len() >= 3, "the added ceramic is cut with the floor in section: {heights:?}");
    }

    #[test]
    fn a_coincident_plain_floor_does_not_cover_an_existing_floors_new_finish_in_section() {
        // Fabio's backyard, 22/12/2026: one floor in the place as he models it, identified
        // correctly in an Existing section, but a New Construction section selected a later
        // plain floor lying coincident in the cut and showed only concrete. Element ids never
        // change and `floor_composition` makes no element, so the later id is another element
        // in the cut; drawn in id order its bands covered the existing floor's new finish and
        // a pick took it. The higher cut top is the surface that shows: its bands draw last.
        let mut s = Session::new();
        let boundary = json!([[0, 0], [8000, 0], [8000, 6000], [0, 6000]]);
        let existing = run(&mut s, "floor", json!({"boundary": boundary, "level": "Level 1"}))["id"].as_u64().unwrap();
        let bricks = json!([
            {"function": "finish", "material": "Brick", "thickness": 10},
            {"function": "structure", "material": "Concrete", "thickness": 200}
        ]);
        // As in his file: no top offset, so the finish lies within the plain floor's depth
        // and only the deeper cut drawing last lets its interface show.
        run(&mut s, "floor_composition", json!({"id": existing, "phase": "New Construction", "layers": bricks}));
        let plain = run(&mut s, "floor", json!({"boundary": boundary, "level": "Level 1"}))["id"].as_u64().unwrap();
        run(&mut s, "modify", json!({"id": plain, "params": {"Phase Created": "New Construction"}}));
        assert!(plain > existing, "the plain floor is the later element, as in the report");
        let section = run(&mut s, "section", json!({"start": [-1000, 3000], "end": [9000, 3000]}))["id"].as_u64().unwrap();
        run(&mut s, "graphics", json!({"view": section, "phase": "New Construction", "phase_filter": "Show Previous + New"}));
        let view = crate::render::section_fit(&s.model, section, 1200, 800);
        let d = crate::render::section(&s.model, section, view);
        // The existing floor's bands are drawn after the plain floor's, so the brick interface
        // stands over the plain concrete instead of under it.
        let last = |owner: u64| d.paint_prims().filter(|(i, _)| d.owners[*i] == Some(owner)).map(|(i, _)| i).max();
        assert!(last(existing) > last(plain), "the higher cut top draws last: existing {:?}, plain {:?}", last(existing), last(plain));
        // And a pick in the cut takes the floor whose finish shows.
        let at = d
            .paint_prims()
            .filter(|(i, _)| d.owners[*i] == Some(existing))
            .find_map(|(_, p)| match p {
                crate::render::Prim::Fill { rings, .. } => rings.first().and_then(|r| r.first()).copied(),
                _ => None,
            })
            .expect("the existing floor is cut");
        let inside = (at.0 + 20.0, at.1 + 2.0);
        assert_eq!(d.pick(inside, 4.0), Some(existing), "the pick takes the floor with the bricks");
    }

    /// The Exterior - 300mm build-up, outside in, as a command takes it.
    fn exterior_layers() -> Value {
        json!([
            {"function": "finish", "material": "Brick", "thickness": 100},
            {"function": "thermal", "material": "Insulation", "thickness": 50},
            {"function": "structure", "material": "Concrete block", "thickness": 140},
            {"function": "finish", "material": "Plaster", "thickness": 10}
        ])
    }

    /// The plain thickness-only types Fabio's project uses; the defaults no longer
    /// ship them, so the real-data tests make them as his file has them.
    fn generic_types(s: &mut Session) {
        for mm in [150.0, 250.0] {
            s.model_mut().types.wall.insert(
                format!("Generic - {mm:.0}mm"),
                crate::model::WallType { thickness: mm, layers: Vec::new(), curtain: None, framing: None },
            );
        }
    }

    fn wall_of(s: &Session, id: u64) -> crate::model::Wall {
        match s.model.elements.get(id) {
            Some(Element::Wall(w)) => w.clone(),
            _ => panic!("wall {id}"),
        }
    }

    fn faces(s: &Session, id: u64, phase: &str) -> (f64, f64) {
        crate::walls::faces_in_phase(&s.model, &wall_of(s, id), Some(phase))
    }

    /// Fabio's case, 26/12/2026: a wall drawn on its centreline gains a 15 mm interior
    /// lining in the renovation. There is no line to pick and nothing to anchor: the wall
    /// is already drawn, its structure stands where it stands, and the lining takes its
    /// 15 mm inside — the exterior face does not move, and neither face moves by half a
    /// finish because the wall happened to be drawn on its centreline. Before the
    /// snapshot, and with no snapshot at all, the wall is exactly as it was.
    #[test]
    fn a_centre_wall_gaining_an_interior_lining_keeps_its_exterior_face() {
        let mut s = Session::new();
        let ids = run(
            &mut s,
            "wall",
            json!({"points": [[0, 0], [8000, 0], [0, 3000], [8000, 3000], [0, 6000], [8000, 6000]], "type": "Exterior - 300mm"}),
        )["ids"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_u64().unwrap())
            .collect::<Vec<_>>();
        // Three separate walls would need three commands; the points above make segments
        // of one run, so take the first three segments as the three cases.
        let (lined_wall, also_lined, untouched) = (ids[0], ids[1], ids[2]);
        let mut lined = exterior_layers();
        lined.as_array_mut().unwrap().push(json!({"function": "finish", "material": "Ceramic tile", "thickness": 15}));
        run(&mut s, "wall_composition", json!({"id": lined_wall, "phase": "New Construction", "layers": lined}));
        run(&mut s, "wall_composition", json!({"id": also_lined, "phase": "New Construction", "layers": lined}));

        for phase in ["Existing", "Demolition"] {
            assert_eq!(faces(&s, lined_wall, phase), (150.0, -150.0), "before the snapshot, as drawn ({phase})");
            assert_eq!(faces(&s, also_lined, phase), (150.0, -150.0), "before the snapshot, as drawn ({phase})");
        }
        assert_eq!(faces(&s, lined_wall, "New Construction"), (150.0, -165.0), "the exterior face stays, the lining goes inside");
        assert_eq!(faces(&s, also_lined, "New Construction"), (150.0, -165.0), "every wall accommodates the finish the same way");
        for phase in ["Existing", "Demolition", "New Construction"] {
            assert_eq!(faces(&s, untouched, phase), (150.0, -150.0), "no snapshot, as today ({phase})");
            assert_eq!(s.model.wall_thickness_at(&wall_of(&s, untouched), Some(phase)), 300.0);
        }
        assert_eq!(s.model.wall_thickness_at(&wall_of(&s, lined_wall), Some("New Construction")), 315.0);
        assert_eq!(s.model.thickness(&wall_of(&s, lined_wall)), 315.0, "no view: the last phase");

        // Applying the composition in force unchanged writes no snapshot.
        run(&mut s, "wall_composition", json!({"id": untouched, "phase": "New Construction", "layers": exterior_layers()}));
        assert!(wall_of(&s, untouched).compositions.is_empty(), "unchanged, it keeps inheriting its type");

        // Renaming and combining phases carries the snapshots.
        run(&mut s, "phase", json!({"name": "New Construction", "rename": "Works"}));
        assert_eq!(wall_of(&s, lined_wall).compositions[0].phase, "Works");
        run(&mut s, "phase", json!({"name": "Works", "delete": true, "into": "Demolition"}));
        assert_eq!(wall_of(&s, lined_wall).compositions[0].phase, "Demolition");
        assert_eq!(faces(&s, lined_wall, "Demolition"), (150.0, -165.0));
    }

    /// Finishes added on either side grow to their own side from the standing core: the
    /// core's faces stay where the type put them and the wall is not displaced.
    #[test]
    fn finishes_grow_outward_from_the_standing_core() {
        let mut s = Session::new();
        let mut ids = Vec::new();
        for y in [0, 3000] {
            ids.push(run(&mut s, "wall", json!({"points": [[0, y], [8000, y]], "type": "Exterior - 300mm"}))["ids"][0].as_u64().unwrap());
        }
        // An exterior finish added: it grows outward only, the interior face stands.
        let mut clad = vec![json!({"function": "finish", "material": "Ceramic tile", "thickness": 20})];
        clad.extend(exterior_layers().as_array().unwrap().iter().cloned());
        run(&mut s, "wall_composition", json!({"id": ids[0], "phase": "New Construction", "layers": clad}));
        assert_eq!(faces(&s, ids[0], "New Construction"), (170.0, -150.0));
        // Finishes both sides: the core's faces stay where the type put them
        // (150 - 100 - 50 = 0 and 0 - 140 = -140), the finishes grow outward from it.
        let mut both = vec![json!({"function": "finish", "material": "Ceramic tile", "thickness": 20})];
        both.extend(exterior_layers().as_array().unwrap().iter().cloned());
        both.push(json!({"function": "finish", "material": "Ceramic tile", "thickness": 15}));
        run(&mut s, "wall_composition", json!({"id": ids[1], "phase": "New Construction", "layers": both}));
        assert_eq!(faces(&s, ids[1], "New Construction"), (170.0, -165.0));
        let bounds = crate::walls::boundaries_at(&s.model, &wall_of(&s, ids[1]), Some("New Construction"));
        assert_eq!((bounds[3], bounds[4]), (0.0, -140.0), "the core stands where it stood");
    }

    /// Fabio's backyard, 26/12/2026: two concrete walls, nothing demolished, a ceramic
    /// finish added — and the wall was displaced outward by the finish's thickness. The
    /// wall as drawn is the reference, whatever line it was drawn on: the concrete stands
    /// where it stands, an exterior ceramic grows outward from the standing face and an
    /// interior one grows inward, and the opposite face does not move.
    #[test]
    fn a_concrete_wall_gaining_ceramic_is_not_displaced_whatever_its_location_line() {
        let mut s = Session::new();
        let ceramic = |outside: bool| {
            let tile = json!({"function": "finish", "material": "Ceramic tile", "thickness": 15});
            let concrete = json!({"function": "structure", "material": "", "thickness": 200});
            if outside { json!([tile, concrete]) } else { json!([concrete, tile]) }
        };
        for (row, location) in
            ["centre", "core-centre", "exterior-finish", "interior-finish", "exterior-core", "interior-core"].iter().enumerate()
        {
            for (side, outside) in [(0, true), (1, false)] {
                let y = (row * 2 + side) as f64 * 3000.0;
                let wall =
                    run(&mut s, "wall", json!({"points": [[0, y], [8000, y]], "type": "Generic - 200mm", "location": location}))["ids"][0]
                        .as_u64()
                        .unwrap();
                let before = faces(&s, wall, "Existing");
                assert_eq!(before.0 - before.1, 200.0, "the concrete as drawn ({location})");
                run(&mut s, "wall_composition", json!({"id": wall, "phase": "New Construction", "layers": ceramic(outside)}));
                let after = faces(&s, wall, "New Construction");
                let bounds = crate::walls::boundaries_at(&s.model, &wall_of(&s, wall), Some("New Construction"));
                if outside {
                    assert_eq!(after, (before.0 + 15.0, before.1), "ceramic outside grows outward ({location})");
                    assert_eq!(&bounds[1..], &[before.0, before.1], "the concrete stands where it stood ({location})");
                } else {
                    assert_eq!(after, (before.0, before.1 - 15.0), "ceramic inside grows inward ({location})");
                    assert_eq!(&bounds[..2], &[before.0, before.1], "the concrete stands where it stood ({location})");
                }
                assert_eq!(faces(&s, wall, "Existing"), before, "the earlier phase is the wall as drawn ({location})");
            }
        }
    }

    /// Fabio's retrofit, 26/12/2026: the structure's thickness may be adjusted in a
    /// snapshot, besides including substrates and finishes — only demolishing it is
    /// refused, and dropping or adding a structure layer with it. A thickened structure
    /// grows about its core's centre, the finishes riding its faces out; a wall drawn
    /// on a core face keeps that face and grows to the other side.
    #[test]
    fn a_wall_snapshot_may_thicken_the_structure_but_never_demolish_it() {
        let mut s = Session::new();
        let wall = run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0]], "type": "Exterior - 300mm"}))["ids"][0].as_u64().unwrap();
        let mut dropped = exterior_layers();
        dropped.as_array_mut().unwrap().remove(2);
        assert!(s.execute("wall_composition", &json!({"id": wall, "phase": "New Construction", "layers": dropped})).is_err());
        let mut added = exterior_layers();
        added.as_array_mut().unwrap().push(json!({"function": "structure", "material": "Concrete", "thickness": 100}));
        assert!(s.execute("wall_composition", &json!({"id": wall, "phase": "New Construction", "layers": added})).is_err());
        let mut demolished = exterior_layers();
        demolished[2]["demolished"] = json!(true);
        let e = s.execute("wall_composition", &json!({"id": wall, "phase": "Demolition", "layers": demolished})).unwrap_err();
        assert!(e.contains("demolish"), "{e}");
        assert!(wall_of(&s, wall).compositions.is_empty(), "nothing was written");

        // The 140 mm block core thickened to 180, material adjusted with it: the core's
        // centre stands at -70, its faces move out 20 each way, and the finishes ride
        // them — 150/-150 becomes 170/-170, nothing else moving.
        let mut thickened = exterior_layers();
        thickened[2]["thickness"] = json!(180);
        thickened[2]["material"] = json!("Concrete");
        run(&mut s, "wall_composition", json!({"id": wall, "phase": "New Construction", "layers": thickened}));
        assert_eq!(faces(&s, wall, "Existing"), (150.0, -150.0), "before, as drawn");
        assert_eq!(faces(&s, wall, "New Construction"), (170.0, -170.0), "the core grows about its centre");
        let bounds = crate::walls::boundaries_at(&s.model, &wall_of(&s, wall), Some("New Construction"));
        assert_eq!((bounds[2], bounds[3]), (20.0, -160.0), "the core's faces, centre still at -70");

        // Drawn on its exterior core face, the same thickening keeps that face and
        // grows inward only.
        let on_core = run(
            &mut s,
            "wall",
            json!({"points": [[0, 3000], [8000, 3000]], "type": "Exterior - 300mm", "location": "exterior-core"}),
        )["ids"][0]
            .as_u64()
            .unwrap();
        let mut thickened = exterior_layers();
        thickened[2]["thickness"] = json!(180);
        run(&mut s, "wall_composition", json!({"id": on_core, "phase": "New Construction", "layers": thickened}));
        assert_eq!(faces(&s, on_core, "Existing"), (150.0, -150.0));
        assert_eq!(faces(&s, on_core, "New Construction"), (150.0, -190.0), "the drawn core face stands");
        let bounds = crate::walls::boundaries_at(&s.model, &wall_of(&s, on_core), Some("New Construction"));
        assert_eq!((bounds[2], bounds[3]), (0.0, -180.0), "the exterior core face on its location line");

        let curtain = run(&mut s, "wall", json!({"points": [[0, 3000], [8000, 3000]], "type": "Curtain Wall"}))["ids"][0].as_u64().unwrap();
        let e =
            s.execute("wall_composition", &json!({"id": curtain, "phase": "New Construction", "layers": exterior_layers()})).unwrap_err();
        assert!(e.contains("curtain"), "{e}");
    }

    /// The corner resolves with both walls' compositions in the view's phase, and
    /// every layer boundary, the added lining's included, turns at the corner on
    /// the diagonal the walls mitre on.
    #[test]
    fn a_corner_resolves_with_both_compositions_and_stays_compound_with_an_added_layer() {
        let mut s = Session::new();
        let ids = run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000]], "type": "Exterior - 300mm"}))["ids"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_u64().unwrap())
            .collect::<Vec<_>>();
        let geometry = |s: &Session, phase: &str| crate::walls::layer_geometry_in_phase(&s.model, ids[0], None, Some(phase));
        let before = geometry(&s, "Existing");
        assert_eq!(before.lines.len(), 5, "four layers, five boundaries");
        // No snapshot yet: a four-layer type's corner is the ordinary mitre, as on
        // the main — the compound corner there is finish/structure/finish only.
        assert!(!before.compound_turns().contains(&Some(5)), "ordinary mitre before");

        let mut lined = exterior_layers();
        lined.as_array_mut().unwrap().push(json!({"function": "finish", "material": "Ceramic tile", "thickness": 15}));
        for id in &ids {
            run(&mut s, "wall_composition", json!({"id": id, "phase": "New Construction", "layers": lined}));
        }
        assert_eq!(geometry(&s, "Existing").lines.len(), 5, "the earlier phase keeps its corner");
        let after = geometry(&s, "New Construction");
        assert_eq!(after.lines.len(), 6, "the added lining is a layer of the corner");
        assert!(
            after.compound_turns().contains(&Some(6)),
            "every boundary turns at the corner with five layers: {:?}",
            after.compound_turns()
        );
    }

    /// Fabio's yard corner, 26/12/2026: ceramic on both concrete walls, and the corner
    /// stood empty on both sides — the compound corner refused the seeded structure of
    /// no material, so the finish bands stopped short of the meeting. The finishes meet
    /// at the corner now, outside and inside, both clad or only one.
    #[test]
    fn ceramic_on_both_concrete_walls_closes_the_corner() {
        for (outside, corner) in [(true, P2(7892.0, 107.0)), (false, P2(8107.0, -107.0))] {
            for clad in [2, 1] {
                let mut s = Session::new();
                let ids = run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000]], "type": "Generic - 200mm"}))["ids"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|v| v.as_u64().unwrap())
                    .collect::<Vec<_>>();
                let tile = json!({"function": "finish", "material": "Ceramic tile", "thickness": 15});
                let concrete = json!({"function": "structure", "material": "", "thickness": 200});
                let layers = if outside { json!([tile, concrete]) } else { json!([concrete, tile]) };
                for id in &ids[..clad] {
                    run(&mut s, "wall_composition", json!({"id": id, "phase": "New Construction", "layers": layers}));
                }
                let band = if outside { 0 } else { 1 };
                // One wall clad on the convex side: its ceramic ends on the
                // neighbour's face, as on site — the corner point past that
                // face is in the air, and the band stops square there.
                let corner = if !outside && clad == 1 { P2(8092.0, -107.0) } else { corner };
                let covered = ids.iter().take(clad).any(|id| {
                    let geo = crate::walls::layer_geometry_in_phase(&s.model, *id, None, Some("New Construction"));
                    assert!(
                        geo.compound_turns().contains(&Some(3)),
                        "compound corner (outside={outside}, clad={clad}): {:?}",
                        geo.compound_turns()
                    );
                    crate::geom::contains(&geo.band(band), corner)
                });
                assert!(covered, "the ceramic closes the corner square (outside={outside}, clad={clad})");
                // The earlier phase is the plain concrete corner, no ceramic band there.
                let geo = crate::walls::layer_geometry_in_phase(&s.model, ids[0], None, Some("Existing"));
                assert_eq!(geo.lines.len(), 2, "one implicit structure layer before");
            }
        }
    }

    /// Fabio's unlike-thickness join, 26/12/2026: a thick wall meeting a thinner one
    /// drew a diagonal triangle and a white sliver. Meetings that were mitred at
    /// 45 degrees stay mitred — a square-end rule turned them straight and left
    /// graphic artefacts on the wall tops — and a finish follows the mitre,
    /// never running inside its neighbour. The corner square is solid throughout.
    #[test]
    fn walls_of_unlike_thickness_meet_square_with_a_clean_step() {
        let covered = |s: &Session, ids: &[u64], phase: &str, lo: P2, hi: P2| {
            let outlines: Vec<_> =
                ids.iter().map(|id| crate::walls::outline_filtered_in_phase(&s.model, *id, None, &|_| true, Some(phase))).collect();
            let mut x = lo.0 + 5.0;
            while x < hi.0 {
                let mut y = lo.1 + 5.0;
                while y < hi.1 {
                    assert!(outlines.iter().any(|o| crate::geom::contains(o, P2(x, y))), "no gap at ({x}, {y}) in {phase}: {outlines:?}");
                    y += 10.0;
                }
                x += 10.0;
            }
            outlines
        };
        // Collinear: 300 mm running into 200 mm, centrelines aligned. The thin
        // wall ends square at the node, a clean step to the thick one's faces,
        // as the main has it where no snapshot is in play.
        let mut s = Session::new();
        let ids = run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0]], "type": "Exterior - 300mm"}))["ids"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_u64().unwrap())
            .collect::<Vec<_>>();
        let thin = run(&mut s, "wall", json!({"points": [[8000, 0], [14000, 0]], "type": "Generic - 200mm"}))["ids"][0].as_u64().unwrap();
        let mut all = ids.clone();
        all.push(thin);
        covered(&s, &all, "Existing", P2(7700.0, -100.0), P2(8300.0, 100.0));
        let outline = crate::walls::outline_filtered_in_phase(&s.model, thin, None, &|_| true, Some("Existing"));
        assert!(outline.iter().all(|p| p.0 >= 8000.0 - 1.0), "the thin wall ends square at the node, a clean step: {outline:?}");
        // With ceramic on the thin wall in the renovation, the step grows by the
        // tile on the clad side and still closes.
        run(
            &mut s,
            "wall_composition",
            json!({"id": thin, "phase": "New Construction", "layers": [
                {"function": "finish", "material": "Ceramic tile", "thickness": 15},
                {"function": "structure", "material": "", "thickness": 200}
            ]}),
        );
        covered(&s, &all, "New Construction", P2(7700.0, -100.0), P2(8300.0, 100.0));

        // Three arms at a node: a thick L and a thin wall running on from its corner,
        // the print's case. The corner square is solid in both phases.
        let mut s = Session::new();
        let mut ids = run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000]], "type": "Exterior - 300mm"}))["ids"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_u64().unwrap())
            .collect::<Vec<_>>();
        let thin = run(&mut s, "wall", json!({"points": [[8000, 0], [14000, 0]], "type": "Generic - 200mm"}))["ids"][0].as_u64().unwrap();
        ids.push(thin);
        // No snapshot: the meeting is the main's mitre, whose diagonal leaves the
        // square's outer triangle open air, as it always has. The solid part
        // west of the node is covered throughout.
        covered(&s, &ids, "Existing", P2(7700.0, -150.0), P2(8000.0, 150.0));

        // An L of unlike thickness, and a T with the thin wall ending on the thick one.
        let mut s = Session::new();
        let mut ids = run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0]], "type": "Exterior - 300mm"}))["ids"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_u64().unwrap())
            .collect::<Vec<_>>();
        ids.push(run(&mut s, "wall", json!({"points": [[8000, 0], [8000, 6000]], "type": "Generic - 200mm"}))["ids"][0].as_u64().unwrap());
        covered(&s, &ids, "Existing", P2(7700.0, -150.0), P2(8000.0, 150.0));

        let mut s = Session::new();
        let mut ids = run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0]], "type": "Exterior - 300mm"}))["ids"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_u64().unwrap())
            .collect::<Vec<_>>();
        ids.push(run(&mut s, "wall", json!({"points": [[4000, 0], [4000, 6000]], "type": "Generic - 200mm"}))["ids"][0].as_u64().unwrap());
        covered(&s, &ids, "Existing", P2(3850.0, -150.0), P2(4150.0, 150.0));
    }

    /// Fabio's real corners, 26/12/2026, from CasaV2: the compound corner refused
    /// them — top attached to the roof, drawn on the exterior-finish line, three arms
    /// at the node — so the finish bands stopped short and the corner stood empty,
    /// while a square-join rule ran other arms' finishes inside their neighbours.
    /// A finish stops at the obstacle it meets; at a corner the two finishes meet
    /// at 45 degrees, neither entering the other nor leaving a void.
    #[test]
    fn real_corners_close_at_forty_five_degrees_and_finishes_stop_at_obstacles() {
        let brick150 = json!([
            {"function": "finish", "material": "Brick", "thickness": 10},
            {"function": "structure", "material": "", "thickness": 150}
        ]);
        // Walls 100386/100387: Generic - 150mm on the exterior-finish line, tops
        // attached, brick added to both. The corner square is x 4600..4610,
        // y 5405..5415, split on its diagonal between the two brick bands.
        let mut s = Session::new();
        generic_types(&mut s);
        let ids = run(
            &mut s,
            "wall",
            json!({"points": [[2415, 5405], [4600, 5405], [4600, 1815]], "type": "Generic - 150mm", "location": "exterior-finish"}),
        )["ids"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_u64().unwrap())
            .collect::<Vec<_>>();
        let floor =
            run(&mut s, "floor", json!({"level": 100001, "boundary": [[2000, 1400], [5000, 1400], [5000, 5800], [2000, 5800]]}))["id"]
                .as_u64()
                .unwrap();
        for id in &ids {
            run(&mut s, "modify", json!({"id": id, "attach_top": floor}));
            run(&mut s, "wall_composition", json!({"id": id, "phase": "New Construction", "layers": brick150}));
        }
        let bands: Vec<_> = ids
            .iter()
            .map(|id| {
                let geo = crate::walls::layer_geometry_in_phase(&s.model, *id, None, Some("New Construction"));
                assert!(
                    geo.compound_turns().contains(&Some(3)),
                    "attached, exterior-finish corner is compound: {:?}",
                    geo.compound_turns()
                );
                geo.band(0)
            })
            .collect();
        for point in [P2(4602.0, 5413.0), P2(4608.0, 5407.0)] {
            let covering = bands.iter().filter(|band| crate::geom::contains(band, point)).count();
            assert_eq!(covering, 1, "the corner square is split at 45 degrees, no void, no overlap, at {point:?}");
        }

        // Walls 100135/100137/100239: brick on the west and north walls, a plain
        // wall running on east from the same node. Three arms, and the brick bands
        // still meet on the diagonal of the corner square x -3615..-3605,
        // y 9615..9625, entering neither the neighbour nor the wall running on.
        let mut s = Session::new();
        generic_types(&mut s);
        let brick250 = json!([
            {"function": "finish", "material": "Brick", "thickness": 10},
            {"function": "structure", "material": "Concrete", "thickness": 250}
        ]);
        let west =
            run(&mut s, "wall", json!({"points": [[-5520, 9490], [-3480, 9490]], "type": "Generic - 250mm"}))["ids"][0].as_u64().unwrap();
        let north =
            run(&mut s, "wall", json!({"points": [[-3480, 9490], [-3480, 17640]], "type": "Generic - 250mm"}))["ids"][0].as_u64().unwrap();
        let _east =
            run(&mut s, "wall", json!({"points": [[-3480, 9490], [2290, 9490]], "type": "Generic - 250mm"}))["ids"][0].as_u64().unwrap();
        for id in [west, north] {
            run(&mut s, "wall_composition", json!({"id": id, "phase": "New Construction", "layers": brick250}));
        }
        let bands: Vec<_> = [west, north]
            .iter()
            .map(|id| {
                let geo = crate::walls::layer_geometry_in_phase(&s.model, *id, None, Some("New Construction"));
                assert!(geo.compound_turns().contains(&Some(3)), "three-arm corner is compound: {:?}", geo.compound_turns());
                geo.band(0)
            })
            .collect();
        for point in [P2(-3613.0, 9617.0), P2(-3607.0, 9623.0)] {
            let covering = bands.iter().filter(|band| crate::geom::contains(band, point)).count();
            assert_eq!(covering, 1, "the three-arm corner square is split at 45 degrees at {point:?}");
        }
        assert!(!crate::geom::contains(&bands[0], P2(-3590.0, 9620.0)), "the west brick does not enter the north wall");
        assert!(!crate::geom::contains(&bands[0], P2(-3400.0, 9620.0)), "nor run on over the east wall");

        // A clad wall ending on a thicker one: its finish stops at the obstacle's
        // face, as it stops at a door, and does not run inside it.
        let mut s = Session::new();
        generic_types(&mut s);
        let _thick = run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0]], "type": "Exterior - 300mm"}))["ids"][0].as_u64().unwrap();
        let stem = run(&mut s, "wall", json!({"points": [[4000, 0], [4000, 6000]], "type": "Generic - 200mm"}))["ids"][0].as_u64().unwrap();
        run(
            &mut s,
            "wall_composition",
            json!({"id": stem, "phase": "New Construction", "layers": [
                {"function": "finish", "material": "Ceramic tile", "thickness": 15},
                {"function": "structure", "material": "", "thickness": 200}
            ]}),
        );
        let geo = crate::walls::layer_geometry_in_phase(&s.model, stem, None, Some("New Construction"));
        assert!(geo.band(0).iter().all(|p| p.1 >= 150.0 - 1e-6), "the ceramic stops at the thick wall's face: {:?}", geo.band(0));
    }

    /// The side pairing at a corner, proved on Fabio's CasaV2 walls 100011/100012
    /// and 100135/100137/100239, 26/12/2026. Walls drawn head to tail round a
    /// corner meet exterior to exterior; reading the neighbour's opposite side
    /// cut both finish bands by the wrong thickness — empty finish square where
    /// the finish is on the corner's inner side (the yard walls, ceramic inside),
    /// overlapped square where it is on the outer side (100386/100387, which
    /// looked right because both finishes are brick). And at a three-arm node
    /// the clad wall corners with the clad neighbour, not with the plain wall
    /// running on: 100137's brick ran through 100135's structure and showed as
    /// a thin line on its far face. Ends offset by the location lines they were
    /// drawn on (100323/100246, 70 mm) still corner compound.
    #[test]
    fn head_to_tail_corners_pair_the_meeting_sides() {
        // Yard walls 100011/100012: Generic - 250mm, ceramic 10 on the exterior
        // side, which is the inner side of this corner. The finish square is
        // x 4595..4605, y -3185..-3175, split on its diagonal, covered once.
        let mut s = Session::new();
        generic_types(&mut s);
        let ids = run(&mut s, "wall", json!({"points": [[-5520, -3310], [4730, -3310], [4730, 1565]], "type": "Generic - 250mm"}))["ids"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_u64().unwrap())
            .collect::<Vec<_>>();
        for id in &ids {
            run(
                &mut s,
                "wall_composition",
                json!({"id": id, "phase": "New Construction", "layers": [
                    {"function": "finish", "material": "Rev Ceramico - Pedra Paulistinha", "thickness": 10},
                    {"function": "structure", "material": "Concrete", "thickness": 250}
                ]}),
            );
        }
        let bands: Vec<_> =
            ids.iter().map(|id| crate::walls::layer_geometry_in_phase(&s.model, *id, None, Some("New Construction")).band(0)).collect();
        for point in [P2(4597.0, -3177.0), P2(4603.0, -3183.0)] {
            let covering = bands.iter().filter(|band| crate::geom::contains(band, point)).count();
            assert_eq!(covering, 1, "the inner finish square is split at 45 degrees, no void, no overlap, at {point:?}: {bands:?}");
        }
        // The outline keeps the mitre the walls had before the snapshot: the
        // corner cap runs on the diagonal, no straight elbow on the wall top.
        let outline = crate::walls::outline_filtered_in_phase(&s.model, ids[0], None, &|_| true, Some("New Construction"));
        assert!(
            outline.iter().any(|p| (p.0 - 4725.0).abs() < 1e-6 && (p.1 + 3305.0).abs() < 1e-6),
            "the cap passes through the centre-line crossing on the diagonal: {outline:?}"
        );

        // Fabio's cement substrate between concrete and ceramic, 26/12/2026: with
        // three layers the separation at the meeting stood out, a gap where the
        // walls should meet. Layer by layer the meeting closes at 45 degrees:
        // the ceramic square and the substrate square are each covered once,
        // no band stopping short and none entering the neighbour.
        let mut s = Session::new();
        generic_types(&mut s);
        let ids = run(&mut s, "wall", json!({"points": [[-5520, -3310], [4730, -3310], [4730, 1565]], "type": "Generic - 250mm"}))["ids"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_u64().unwrap())
            .collect::<Vec<_>>();
        let layers = json!([
            {"function": "finish", "material": "Ceramic", "thickness": 10},
            {"function": "substrate", "material": "Cement", "thickness": 20},
            {"function": "structure", "material": "Concrete", "thickness": 250},
        ]);
        for id in &ids {
            run(&mut s, "wall_composition", json!({"id": id, "phase": "New Construction", "layers": layers}));
        }
        let ceramic: Vec<Vec<P2>> =
            ids.iter().map(|id| crate::walls::layer_geometry_in_phase(&s.model, *id, None, Some("New Construction")).band(0)).collect();
        let substrate: Vec<Vec<P2>> =
            ids.iter().map(|id| crate::walls::layer_geometry_in_phase(&s.model, *id, None, Some("New Construction")).band(1)).collect();
        for point in [P2(4577.0, -3157.0), P2(4583.0, -3163.0)] {
            let covering = ceramic.iter().filter(|band| crate::geom::contains(band, point)).count();
            assert_eq!(covering, 1, "the ceramic square is split at 45 degrees at {point:?}: {ceramic:?}");
        }
        for point in [P2(4589.0, -3169.0), P2(4601.0, -3181.0)] {
            let covering = substrate.iter().filter(|band| crate::geom::contains(band, point)).count();
            assert_eq!(covering, 1, "the substrate square is split at 45 degrees at {point:?}: {substrate:?}");
            assert!(ceramic.iter().all(|band| !crate::geom::contains(band, point)), "no ceramic enters the substrate square at {point:?}");
        }

        // Three arms: the north wall's brick corners with the west wall's, and
        // does not run south through the west wall's structure.
        let mut s = Session::new();
        generic_types(&mut s);
        let brick250 = json!([
            {"function": "finish", "material": "Brick", "thickness": 10},
            {"function": "structure", "material": "Concrete", "thickness": 250}
        ]);
        let west =
            run(&mut s, "wall", json!({"points": [[-5520, 9490], [-3480, 9490]], "type": "Generic - 250mm"}))["ids"][0].as_u64().unwrap();
        let north =
            run(&mut s, "wall", json!({"points": [[-3480, 9490], [-3480, 17640]], "type": "Generic - 250mm"}))["ids"][0].as_u64().unwrap();
        let _east =
            run(&mut s, "wall", json!({"points": [[-3480, 9490], [2290, 9490]], "type": "Generic - 250mm"}))["ids"][0].as_u64().unwrap();
        for id in [west, north] {
            run(&mut s, "wall_composition", json!({"id": id, "phase": "New Construction", "layers": brick250}));
        }
        let north_band = crate::walls::layer_geometry_in_phase(&s.model, north, None, Some("New Construction")).band(0);
        assert!(
            !crate::geom::contains(&north_band, P2(-3610.0, 9500.0)),
            "the north brick does not enter the west wall's structure: {north_band:?}"
        );
        assert!(north_band.iter().all(|p| p.1 >= 9615.0 - 1e-6), "the north brick stops at the west wall's core face: {north_band:?}");

        // Ends offset 70 mm by their location lines: 100323 westward from
        // (-3600, 9540), 100246 southward to (-3530, 9540), brick on the
        // interior side of both. The corner is compound all the same, and the
        // brick square x -3615..-3605, y 9615..9625 is covered once.
        let mut s = Session::new();
        generic_types(&mut s);
        let brick_in = json!([
            {"function": "structure", "material": "", "thickness": 150},
            {"function": "finish", "material": "Brick", "thickness": 10}
        ]);
        let small =
            run(&mut s, "wall", json!({"points": [[-3600, 9540], [-5570, 9540]], "type": "Generic - 150mm"}))["ids"][0].as_u64().unwrap();
        let return_wall =
            run(&mut s, "wall", json!({"points": [[-3530, 17700], [-3530, 9540]], "type": "Generic - 150mm"}))["ids"][0].as_u64().unwrap();
        for id in [small, return_wall] {
            run(&mut s, "wall_composition", json!({"id": id, "phase": "New Construction", "layers": brick_in}));
        }
        let bands: Vec<_> = [small, return_wall]
            .iter()
            .map(|id| {
                let geo = crate::walls::layer_geometry_in_phase(&s.model, *id, None, Some("New Construction"));
                assert!(geo.compound_turns().contains(&Some(3)), "offset ends still corner compound: {:?}", geo.compound_turns());
                geo.band(1)
            })
            .collect();
        for point in [P2(-3614.0, 9616.0), P2(-3606.0, 9624.0)] {
            let covering = bands.iter().filter(|band| crate::geom::contains(band, point)).count();
            assert_eq!(covering, 1, "the offset corner's brick square is covered once at {point:?}: {bands:?}");
        }

        // A stacked node, 26/12/2026 night: 100323's brick meets the unclad
        // 100248 at (-5570, 9540), with the clad 100318 ending near the same
        // node. The clad wall took the diagonal cap and the unclad one kept a
        // straight cap across the corner square, so their outlines overlapped
        // there and the brick advanced over the neighbour's top, striped where
        // the tops disputed it. The corner is shared: both caps run on the
        // diagonal and the square is covered once.
        let mut s = Session::new();
        generic_types(&mut s);
        let small =
            run(&mut s, "wall", json!({"points": [[-3600, 9540], [-5570, 9540]], "type": "Generic - 150mm"}))["ids"][0].as_u64().unwrap();
        let plain =
            run(&mut s, "wall", json!({"points": [[-5570, 9540], [-5570, 1890]], "type": "Generic - 150mm"}))["ids"][0].as_u64().unwrap();
        let stacked =
            run(&mut s, "wall", json!({"points": [[-5520, 9490], [-5520, 17160]], "type": "Generic - 250mm"}))["ids"][0].as_u64().unwrap();
        run(&mut s, "wall_composition", json!({"id": small, "phase": "New Construction", "layers": brick_in}));
        run(
            &mut s,
            "wall_composition",
            json!({"id": plain, "phase": "New Construction", "layers": [
                {"function": "structure", "material": "Concrete", "thickness": 150}
            ]}),
        );
        run(
            &mut s,
            "wall_composition",
            json!({"id": stacked, "phase": "New Construction", "layers": [
                {"function": "structure", "material": "Concrete", "thickness": 250},
                {"function": "finish", "material": "Brick", "thickness": 10}
            ]}),
        );
        let outlines: Vec<_> = [small, plain]
            .iter()
            .map(|id| crate::walls::outline_filtered_in_phase(&s.model, *id, None, &|_| true, Some("New Construction")))
            .collect();
        for point in [P2(-5600.0, 9500.0), P2(-5520.0, 9580.0)] {
            let covering = outlines.iter().filter(|outline| crate::geom::contains(outline, point)).count();
            assert_eq!(covering, 1, "the stacked corner square is covered once at {point:?}: {outlines:?}");
        }

        // A finish that exists only on walls: the geometry phase a view is
        // built in follows wall compositions too, or the new finish is read in
        // the last phase and stands in the existing view — a strip of it along
        // the terrace floor's edge in Fabio's photos, where it should not be.
        let mut s = Session::new();
        generic_types(&mut s);
        let wall =
            run(&mut s, "wall", json!({"points": [[4730, 21440], [4730, 10690]], "type": "Generic - 250mm"}))["ids"][0].as_u64().unwrap();
        run(
            &mut s,
            "wall_composition",
            json!({"id": wall, "phase": "New Construction", "layers": [
                {"function": "structure", "material": "Concrete", "thickness": 250},
                {"function": "finish", "material": "Rev Ceramico - Pedra Paulistinha", "thickness": 10}
            ]}),
        );
        let existing = crate::graphics::Graphics { phase: Some("Existing".to_string()), ..Default::default() };
        assert_eq!(
            crate::graphics::Phased::of(&s.model, &existing).phase.as_deref(),
            Some("Existing"),
            "the existing view builds its walls in the existing phase"
        );
        let reform = crate::graphics::Graphics { phase: Some("New Construction".to_string()), ..Default::default() };
        assert_eq!(crate::graphics::Phased::of(&s.model, &reform).phase.as_deref(), Some("New Construction"));
    }

    /// Fabio's small wall, 26/12/2026: Generic - 150mm, top attached, a Brick finish
    /// added in the dialog landed after the structure — the interior side, layers
    /// running exterior in — so the outside stayed concrete with a strip of brick at
    /// the base. The order is the side: brick before the structure clads the exterior
    /// face at its full height, attached top and all, and swapping the order through
    /// the command swaps the face it stands on.
    #[test]
    fn a_brick_finish_stands_on_the_side_its_order_says_attached_top_and_all() {
        let mut s = Session::new();
        generic_types(&mut s);
        let wall = run(&mut s, "wall", json!({"points": [[0, 0], [1970, 0]], "type": "Generic - 150mm"}))["ids"][0].as_u64().unwrap();
        let floor =
            run(&mut s, "floor", json!({"level": 100001, "boundary": [[-500, -500], [2500, -500], [2500, 500], [-500, 500]]}))["id"]
                .as_u64()
                .unwrap();
        run(&mut s, "modify", json!({"id": wall, "attach_top": floor}));
        let brick = json!({"function": "finish", "material": "Brick", "thickness": 10});
        let concrete = json!({"function": "structure", "material": "Concrete", "thickness": 150});
        // As the dialog seeded it then: structure first, brick inside.
        run(&mut s, "wall_composition", json!({"id": wall, "phase": "New Construction", "layers": [concrete.clone(), brick.clone()]}));
        assert_eq!(
            crate::walls::boundaries_at(&s.model, &wall_of(&s, wall), Some("New Construction")),
            vec![75.0, -75.0, -85.0],
            "brick inside: the exterior face is the concrete's"
        );
        // Moved above the structure, as the arrows do: brick outside, core unmoved.
        run(&mut s, "wall_composition", json!({"id": wall, "phase": "New Construction", "layers": [brick, concrete]}));
        assert_eq!(
            crate::walls::boundaries_at(&s.model, &wall_of(&s, wall), Some("New Construction")),
            vec![85.0, 75.0, -75.0],
            "brick outside, structure where it stood"
        );
        let standing = wall_of(&s, wall);
        let layers = s.model.wall_layers_at(&standing, Some("New Construction"));
        assert_eq!(layers[0].material, "Brick", "the exterior layer is the brick");
        // The attached top still governs the height, and the brick band is the wall's
        // whole length at the exterior face — no strip at the base.
        assert!((s.model.top_z(&wall_of(&s, wall)) - 2800.0).abs() < 1e-6, "attached under the slab");
        let geo = crate::walls::layer_geometry_in_phase(&s.model, wall, None, Some("New Construction"));
        assert!(crate::geom::contains(&geo.band(0), P2(985.0, 80.0)), "brick at the exterior face, mid-wall");
    }

    /// Fabio's wall 100323 (recreated as 100399), 27/12/2026: base at Laje (5100),
    /// top constraint at Telhado (5200), top attached to the roof — and the brick
    /// band standing 10 mm past the roof's gable line (y 9615..9625 against the
    /// roof's edge at 9615). The structure, inside the roof's plan, rose to the
    /// roof; the brick, outside it, stopped at the wall's own top: a strip of
    /// brick 100 mm tall at its base and grey above. What a wall is attached to
    /// holds across its whole thickness, finish included.
    #[test]
    fn a_finish_past_the_roofs_edge_rises_with_the_attached_wall() {
        let mut s = Session::new();
        generic_types(&mut s);
        // Westward, as 100323 was drawn: exterior south, brick inside to the north,
        // its band at y 75..85 with the roof's edge along the structure's face, y 75.
        let wall = run(&mut s, "wall", json!({"points": [[0, 0], [-1970, 0]], "type": "Generic - 150mm"}))["ids"][0].as_u64().unwrap();
        let roof = run(
            &mut s,
            "roof",
            json!({"boundary": [[-2500, -1000], [500, -1000], [500, 75], [-2500, 75]], "slope": 0, "offset": 600}),
        )["id"]
            .as_u64()
            .unwrap();
        run(&mut s, "modify", json!({"id": wall, "attach_top": roof}));
        run(
            &mut s,
            "wall_composition",
            json!({"id": wall, "phase": "New Construction", "layers": [
                {"function": "structure", "material": "Concrete", "thickness": 150},
                {"function": "finish", "material": "Brick", "thickness": 10}
            ]}),
        );
        let own_top = s.model.own_top(&wall_of(&s, wall));
        let brick = P2(-985.0, 80.0);
        let prisms = crate::walls::prisms_in_phase(&s.model, wall, true, None, Some("New Construction"));
        let tops: Vec<f64> = prisms.iter().filter(|p| crate::geom::contains(&p.ring, brick)).map(|p| p.top.at(brick)).collect();
        assert!(
            tops.iter().any(|top| *top > own_top + 100.0),
            "the brick band rises to the roof with the structure, not to its own top {own_top}: {tops:?}"
        );
        assert!(tops.iter().all(|top| (*top - own_top).abs() > 1.0), "no strip of brick left standing at the wall's own top: {tops:?}");
        // The structure's top is the roof's underside, as it always was.
        let core = P2(-985.0, 0.0);
        let core_top = prisms.iter().filter(|p| crate::geom::contains(&p.ring, core)).map(|p| p.top.at(core)).fold(0.0, f64::max);
        assert!(core_top > own_top + 100.0, "the structure still follows the roof: {core_top}");
    }

    /// Fabio's flip, 26/12/2026: flipping a wall with a snapshot displaced its
    /// structure, by however much the location line it was drawn on sat off the core.
    /// The snapshot flips with the wall now — layers reversed, demolished marks riding
    /// them — and the core stays exactly where it was drawn on all six location lines,
    /// the ceramic trading outside for inside.
    #[test]
    fn flipping_a_wall_with_a_snapshot_keeps_its_structure_where_it_stands() {
        for location in ["centre", "core-centre", "exterior-finish", "interior-finish", "exterior-core", "interior-core"] {
            let mut s = Session::new();
            let wall = run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0]], "type": "Exterior - 300mm", "location": location}))["ids"]
                [0]
            .as_u64()
            .unwrap();
            let mut clad = vec![json!({"function": "finish", "material": "Ceramic tile", "thickness": 15})];
            clad.extend(exterior_layers().as_array().unwrap().iter().cloned());
            run(&mut s, "wall_composition", json!({"id": wall, "phase": "New Construction", "layers": clad}));
            // Boundaries are mm to the left of the line: eastward, that is +y, and the
            // block core is boundaries 3..4 of ceramic/brick/insulation/block/plaster.
            let before = crate::walls::boundaries_at(&s.model, &wall_of(&s, wall), Some("New Construction"));
            let core_before = (before[3], before[4]);
            run(&mut s, "flip", json!({"ids": [wall]}));
            // Westward now: left is -y, so a boundary's physical y is its negation.
            // The reversed build-up is plaster/block/insulation/brick/ceramic.
            let after = crate::walls::boundaries_at(&s.model, &wall_of(&s, wall), Some("New Construction"));
            assert_eq!((-after[2], -after[1]), core_before, "the structure stands ({location}): {before:?} -> {after:?}");
            assert_eq!(after.len(), before.len(), "same build-up, mirrored ({location})");
            let standing = wall_of(&s, wall);
            let layers = s.model.wall_layers_at(&standing, Some("New Construction"));
            assert_eq!(layers.first().map(|l| l.material.as_str()), Some("Plaster"), "exterior is the old interior ({location})");
            assert_eq!(layers.last().map(|l| l.material.as_str()), Some("Ceramic tile"), "the ceramic is inside now ({location})");
            // Flipping back restores the wall as drawn.
            run(&mut s, "flip", json!({"ids": [wall]}));
            assert_eq!(
                crate::walls::boundaries_at(&s.model, &wall_of(&s, wall), Some("New Construction")),
                before,
                "flip twice ({location})"
            );
        }

        // A demolished mark rides its layer through the flip: plaster marked in the
        // demolition, flipped, is the exterior layer there and gone in the next phase.
        let mut s = Session::new();
        let wall = run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0]], "type": "Exterior - 300mm"}))["ids"][0].as_u64().unwrap();
        let mut marked = exterior_layers();
        marked[3]["demolished"] = json!(true);
        run(&mut s, "wall_composition", json!({"id": wall, "phase": "Demolition", "layers": marked}));
        run(&mut s, "flip", json!({"ids": [wall]}));
        let standing = wall_of(&s, wall);
        let layers = s.model.wall_layers_at(&standing, Some("Demolition"));
        assert!(layers[0].demolished && layers[0].material == "Plaster", "the mark rides the plaster: {layers:?}");
        assert_eq!(s.model.wall_demolished_layers_at(&wall_of(&s, wall), Some("Demolition")).len(), 1);
        let after = s.model.wall_layers_at(&standing, Some("New Construction"));
        assert!(after.iter().all(|l| !l.demolished && l.material != "Plaster"), "gone after: {after:?}");

        // And a corner still closes after one of its walls flips.
        let mut s = Session::new();
        let ids = run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000]], "type": "Generic - 200mm"}))["ids"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_u64().unwrap())
            .collect::<Vec<_>>();
        let layers = json!([
            {"function": "finish", "material": "Ceramic tile", "thickness": 15},
            {"function": "structure", "material": "", "thickness": 200}
        ]);
        for id in &ids {
            run(&mut s, "wall_composition", json!({"id": id, "phase": "New Construction", "layers": layers}));
        }
        run(&mut s, "flip", json!({"ids": [ids[0]]}));
        // The flip trades exterior for interior around a structure that stands:
        // the ceramic stays on the north face it was drawn on (y 100..115), now
        // the interior one, and its band still runs to the neighbour's west
        // ceramic face (x 7885) and meets it at the corner, no gap: covered
        // just west of that face, on the band — a point no other band reaches.
        let covered = ids.iter().any(|id| {
            let geo = crate::walls::layer_geometry_in_phase(&s.model, *id, None, Some("New Construction"));
            (0..geo.lines.len() - 1).any(|k| crate::geom::contains(&geo.band(k), P2(7880.0, 107.0)))
        });
        assert!(covered, "no gap at the corner after the flip");
    }

    /// A finish marked demolished stays in the Demolition build-up at its real thickness
    /// and is marked in plan, section and 3D, only that layer; the next phase's
    /// composition no longer carries it and nothing is marked.
    #[test]
    fn a_wall_layer_marked_demolished_is_shown_red_in_that_phase_only() {
        let mut s = Session::new();
        let wall = run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0]], "type": "Exterior - 300mm"}))["ids"][0].as_u64().unwrap();
        let mut marked = exterior_layers();
        marked[3]["demolished"] = json!(true);
        run(&mut s, "wall_composition", json!({"id": wall, "phase": "Demolition", "layers": marked}));
        let mut bare = exterior_layers();
        bare.as_array_mut().unwrap().pop();
        run(&mut s, "wall_composition", json!({"id": wall, "phase": "New Construction", "layers": bare}));
        assert_eq!(s.model.wall_thickness_at(&wall_of(&s, wall), Some("Demolition")), 300.0, "at its real thickness");
        assert_eq!(s.model.wall_thickness_at(&wall_of(&s, wall), Some("New Construction")), 290.0, "gone after");

        let wash = Rgb(241, 201, 198);
        let washed = |s: &Session| {
            owned(&plan(s, 100000), wall).iter().any(|p| matches!(p, crate::render::Prim::Fill { color, .. } if *color == wash))
        };
        run(&mut s, "graphics", json!({"view": 100000, "phase": "Existing", "phase_filter": "Show Previous + Demolished"}));
        assert!(!washed(&s), "the existing plan shows the plaster standing");
        run(&mut s, "graphics", json!({"view": 100000, "phase": "Demolition"}));
        assert!(washed(&s), "the demolition plan washes the marked layer's band");
        run(&mut s, "graphics", json!({"view": 100000, "phase": "New Construction"}));
        assert!(!washed(&s), "after the demolition nothing is marked");

        // In section the same band is washed, and only there.
        let section = run(&mut s, "section", json!({"start": [4000, -3000], "end": [4000, 3000]}))["id"].as_u64().unwrap();
        run(&mut s, "graphics", json!({"view": section, "phase": "Demolition", "phase_filter": "Show Previous + Demolished"}));
        let view = crate::render::section_fit(&s.model, section, 1200, 800);
        let d = crate::render::section(&s.model, section, view);
        assert!(
            d.paint_prims()
                .any(|(i, p)| d.owners[i] == Some(wall) && matches!(p, crate::render::Prim::Fill { color, .. } if *color == wash)),
            "the demolition section washes the marked layer"
        );

        // In 3D only the marked layer is red: the plaster band, y in [-150, -140].
        run(&mut s, "graphics", json!({"view": "{3D}", "phase": "Demolition", "phase_filter": "Show Previous + Demolished"}));
        let scene = crate::view3d::Scene::new_for_view(&s.model, s.model.default_3d());
        let look = crate::graphics::Look::of_3d(&s.model);
        let red = Rgb(200, 40, 30);
        let facets: Vec<_> = scene.facets(&look).filter(|f| f.owner == wall).collect();
        let red_facets: Vec<_> = facets.iter().filter(|f| f.color == red).collect();
        assert!(!red_facets.is_empty(), "the marked layer is red in 3D");
        assert!(
            red_facets.iter().all(|f| f.corners.iter().all(|q| (-150.001..=-139.999).contains(&q[1]))),
            "only the plaster band is red: {:?}",
            red_facets.iter().flat_map(|f| f.corners.map(|q| q[1])).collect::<Vec<_>>()
        );
    }

    /// There is no right sequence for configuring the phases: a designer may adjust
    /// the existing build-up to get the design right, then mark the demolition and
    /// set the later phases, or visit them in any other order, applying once at the
    /// end. Every order that adjusts Existing and marks the exterior finish
    /// demolished in Demolition seeds New Construction's list without that finish
    /// and with the structure standing in it, and Apply writes only the phases
    /// edited, in phase order.
    #[test]
    fn a_wall_draft_seeds_the_next_phase_without_the_demolished_finish_in_any_order() {
        use crate::model::{Function, Layer, WallComposition, WallCompositionDraft};

        let mut s = Session::new();
        let id = run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0]], "type": "Exterior - 300mm"}))["ids"][0].as_u64().unwrap();
        let wall = wall_of(&s, id);
        let ty = s.model.types.wall[&wall.type_name].clone();
        let phases = s.model.phases.clone();
        // One sitting, driven as the dialog drives it: enter a phase, leave it with
        // the layers as they stand there. `edit` thickens the interior plaster;
        // `demolish` marks the exterior brick; `clad` adds a ceramic finish outside;
        // `look` changes nothing.
        let sitting = |steps: &[(&str, &str)]| {
            let mut draft = WallCompositionDraft::default();
            let mut shown = Vec::new();
            for (phase, act) in steps {
                let mut layers = draft.enter(&wall, &phases, phase, &ty);
                shown = layers.clone();
                match *act {
                    "edit" => layers.iter_mut().find(|l| l.material == "Plaster").unwrap().thickness = 12.0,
                    "demolish" => layers.iter_mut().find(|l| l.material == "Brick").unwrap().demolished = true,
                    "clad" => layers.insert(
                        0,
                        Layer { function: Function::Finish, material: "Ceramic tile".into(), thickness: 15.0, ..Default::default() },
                    ),
                    _ => {}
                }
                draft.leave(WallComposition::new((*phase).into(), layers));
            }
            (draft, shown)
        };
        fn materials(layers: &[Layer]) -> Vec<&str> {
            layers.iter().map(|l| l.material.as_str()).collect()
        }
        // Existing adjusted first, then the demolition marked.
        let (draft, shown) = sitting(&[("Existing", "edit"), ("Demolition", "demolish"), ("New Construction", "look")]);
        assert_eq!(materials(&shown), ["Insulation", "Concrete block", "Plaster"], "no brick, the structure standing: {shown:?}");
        assert_eq!(
            draft.edited_in_phase_order(&phases).iter().map(|c| c.phase.as_str()).collect::<Vec<_>>(),
            ["Existing", "Demolition"],
            "only the phases edited are written"
        );
        // New Construction looked at first, before anything is edited.
        let (_, shown) =
            sitting(&[("New Construction", "look"), ("Existing", "edit"), ("Demolition", "demolish"), ("New Construction", "look")]);
        assert_eq!(materials(&shown), ["Insulation", "Concrete block", "Plaster"], "though New Construction was looked at first");
        // The demolition marked before the existing build-up is adjusted.
        let (_, shown) = sitting(&[("Demolition", "demolish"), ("Existing", "edit"), ("New Construction", "look")]);
        assert_eq!(materials(&shown), ["Insulation", "Concrete block", "Plaster"], "though the demolition was marked first");
        // New Construction looked at while the brick still stands there, then marked.
        let (_, shown) =
            sitting(&[("Existing", "edit"), ("New Construction", "look"), ("Demolition", "demolish"), ("New Construction", "look")]);
        assert_eq!(materials(&shown), ["Insulation", "Concrete block", "Plaster"], "though the brick stood when looked at");
        // Only the demolition marked, nothing else touched.
        let (draft, shown) = sitting(&[("Demolition", "demolish"), ("New Construction", "look")]);
        assert_eq!(materials(&shown), ["Insulation", "Concrete block", "Plaster"], "with only the demolition marked");
        assert_eq!(draft.edited_in_phase_order(&phases).len(), 1, "only Demolition is written");
        // A finish added in New Construction first stands as made, whichever earlier
        // phase is edited afterwards, and the writing order is the phases' own.
        let (draft, shown) =
            sitting(&[("New Construction", "clad"), ("Existing", "edit"), ("Demolition", "demolish"), ("New Construction", "look")]);
        assert_eq!(materials(&shown), ["Ceramic tile", "Brick", "Insulation", "Concrete block", "Plaster"], "the added finish stands");
        assert_eq!(
            draft.edited_in_phase_order(&phases).iter().map(|c| c.phase.as_str()).collect::<Vec<_>>(),
            ["Existing", "Demolition", "New Construction"]
        );
        // Applying the sitting writes those phases and no other: the phase merely
        // looked at keeps inheriting, and the demolished brick is gone from New
        // Construction's build-up in the model, the structure standing.
        let (draft, _) = sitting(&[("Existing", "edit"), ("Demolition", "demolish"), ("New Construction", "look")]);
        for c in draft.edited_in_phase_order(&phases) {
            run(&mut s, "wall_composition", json!({"id": id, "phase": c.phase, "layers": c.layers}));
        }
        let applied = wall_of(&s, id);
        assert_eq!(
            applied.compositions.iter().map(|c| c.phase.as_str()).collect::<Vec<_>>(),
            ["Existing", "Demolition"],
            "the looked-at phase was not written"
        );
        let standing = applied.composition_at(&phases, "New Construction", &ty);
        assert_eq!(materials(&standing), ["Insulation", "Concrete block", "Plaster"], "the brick is gone, the structure stands");
        assert_eq!(faces(&s, id, "New Construction"), (50.0, -152.0), "the wall shrinks by the brick, the plaster 2 thicker inside");
    }

    /// A layer laid in a phase is new work there and existing after, read from the
    /// build-up before it where nobody marked it: a lining added in New Construction,
    /// plaster demolished in Demolition and laid again like it, and a finish replaced
    /// by one like it with the designer's mark saying so. A wall with no snapshot, and
    /// a snapshot of the wall as drawn, are existing work in every phase.
    #[test]
    fn a_wall_layer_laid_in_a_phase_is_new_there_and_existing_after() {
        use crate::model::LayerStatus::{Demolished, Existing, New};
        let statuses = |s: &Session, id: u64, phase: &str| s.model.wall_layer_statuses_at(&wall_of(s, id), Some(phase));

        let mut s = Session::new();
        run(&mut s, "phase", json!({"name": "Furniture"}));
        let wall = run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0]], "type": "Exterior - 300mm"}))["ids"][0].as_u64().unwrap();
        for phase in ["Existing", "Demolition", "New Construction", "Furniture"] {
            assert_eq!(statuses(&s, wall, phase), [Existing; 4], "no snapshot, as today ({phase})");
        }
        // A snapshot of the wall as drawn, in the first phase: existing throughout.
        run(&mut s, "wall_composition", json!({"id": wall, "phase": "Existing", "layers": exterior_layers()}));
        assert_eq!(statuses(&s, wall, "Existing"), [Existing; 4], "the wall as drawn is existing work");
        // A lining laid in New Construction is new there, existing in Furniture, and
        // nothing before it changes.
        let mut lined = exterior_layers();
        lined.as_array_mut().unwrap().push(json!({"function": "finish", "material": "Ceramic tile", "thickness": 15}));
        run(&mut s, "wall_composition", json!({"id": wall, "phase": "New Construction", "layers": lined}));
        assert_eq!(statuses(&s, wall, "Demolition"), [Existing; 4], "before the lining");
        assert_eq!(statuses(&s, wall, "New Construction"), [Existing, Existing, Existing, Existing, New], "the lining is new work");
        assert_eq!(statuses(&s, wall, "Furniture"), [Existing; 5], "inherited, it stands as existing work");

        // Plaster demolished in Demolition and laid again like it in New Construction:
        // new there, though no mark says so — the demolished plaster no longer stands
        // in the phase before to answer for it.
        let mut s = Session::new();
        let wall = run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0]], "type": "Exterior - 300mm"}))["ids"][0].as_u64().unwrap();
        let mut marked = exterior_layers();
        marked[3]["demolished"] = json!(true);
        run(&mut s, "wall_composition", json!({"id": wall, "phase": "Demolition", "layers": marked}));
        assert_eq!(statuses(&s, wall, "Demolition"), [Existing, Existing, Existing, Demolished]);
        run(&mut s, "wall_composition", json!({"id": wall, "phase": "New Construction", "layers": exterior_layers()}));
        assert_eq!(statuses(&s, wall, "New Construction"), [Existing, Existing, Existing, New], "the plaster laid again is new");

        // Replaced by one like it with no demolition marked, the build-up cannot tell:
        // unmarked it is existing, and the designer's mark says it is new.
        let mut s = Session::new();
        let wall = run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0]], "type": "Exterior - 300mm"}))["ids"][0].as_u64().unwrap();
        let mut remarked = exterior_layers();
        remarked[3]["new"] = json!(true);
        run(&mut s, "wall_composition", json!({"id": wall, "phase": "New Construction", "layers": remarked}));
        assert_eq!(statuses(&s, wall, "New Construction"), [Existing, Existing, Existing, New], "marked new, it is new");
        // The mark is saved with the layer, and a file of the format before it reads
        // with no mark, the layer new by derivation alone where it is laid.
        let mut file: Value = serde_json::from_str(&s.model.to_json().unwrap()).unwrap();
        assert_eq!(file["format"], crate::model::FORMAT);
        assert_eq!(file["elements"][wall.to_string()]["compositions"][0]["layers"][3]["new"], json!(true));
        file["format"] = json!(80);
        for layer in file["elements"][wall.to_string()]["compositions"][0]["layers"].as_array_mut().unwrap() {
            layer.as_object_mut().unwrap().remove("new");
        }
        let (back, _) = crate::model::Model::read(&file.to_string()).unwrap();
        let Some(Element::Wall(w)) = back.elements.get(wall) else { panic!("wall") };
        assert_eq!(
            back.wall_layer_statuses_at(w, Some("New Construction")),
            [Existing; 4],
            "a file before the mark reads, and the plaster stands as existing"
        );
        // The structure is never marked new, as it is never demolished.
        let mut structure = exterior_layers();
        structure[2]["new"] = json!(true);
        let e = s.execute("wall_composition", &json!({"id": wall, "phase": "Demolition", "layers": structure})).unwrap_err();
        assert!(e.contains("never marked new") || e.contains("cannot be marked new"), "{e}");

        // A new project draws new work solid red where a filter overrides it; a file
        // that leaves the overrides out — an existing project — opens with none for
        // new work, drawn as it was saved until its designer defines one.
        assert!(s.model.phase_overrides.contains_key(&super::Status::New), "a new project has the new-work override");
        let mut file: Value = serde_json::from_str(&s.model.to_json().unwrap()).unwrap();
        file.as_object_mut().unwrap().remove("phase_overrides");
        let (back, _) = crate::model::Model::read(&file.to_string()).unwrap();
        assert!(!back.phase_overrides.contains_key(&super::Status::New), "an existing project gains no override by opening");
    }

    /// There is no right sequence for configuring the phases, marking new work
    /// included: whichever order Existing is adjusted, the plaster demolished and
    /// the lining laid and marked, Apply writes the same snapshots and the lining is
    /// new in its phase and existing after. A mark made in one phase is not seeded
    /// into a later one's list, whichever is visited first.
    #[test]
    fn marking_a_wall_layer_new_seeds_no_later_phase_in_any_order() {
        use crate::model::{Function, Layer, LayerStatus, WallComposition, WallCompositionDraft};

        let mut s = Session::new();
        run(&mut s, "phase", json!({"name": "Furniture"}));
        let id = run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0]], "type": "Exterior - 300mm"}))["ids"][0].as_u64().unwrap();
        let wall = wall_of(&s, id);
        let ty = s.model.types.wall[&wall.type_name].clone();
        let phases = s.model.phases.clone();
        let sitting = |steps: &[(&str, &str)]| {
            let mut draft = WallCompositionDraft::default();
            let mut shown = Vec::new();
            for (phase, act) in steps {
                let mut layers = draft.enter(&wall, &phases, phase, &ty);
                shown = layers.clone();
                match *act {
                    "edit" => layers.iter_mut().find(|l| l.material == "Insulation").unwrap().thickness = 60.0,
                    "demolish" => layers.iter_mut().find(|l| l.material == "Plaster").unwrap().demolished = true,
                    "clad" => layers.push(Layer {
                        function: Function::Finish,
                        material: "Ceramic tile".into(),
                        thickness: 15.0,
                        new: true,
                        ..Default::default()
                    }),
                    _ => {}
                }
                draft.leave(WallComposition::new((*phase).into(), layers));
            }
            (draft, shown)
        };
        // The lining marked new in New Construction is not seeded marked into
        // Furniture, whether Furniture is looked at before or after the marking.
        for steps in [
            [("New Construction", "clad"), ("Furniture", "look")].as_slice(),
            [("Furniture", "look"), ("New Construction", "clad"), ("Furniture", "look")].as_slice(),
            [("Existing", "edit"), ("New Construction", "clad"), ("Furniture", "look")].as_slice(),
        ] {
            let (_, shown) = sitting(steps);
            let ceramic = shown.iter().find(|l| l.material == "Ceramic tile").expect("the lining stands in Furniture");
            assert!(!ceramic.new, "the mark belongs to New Construction: {shown:?}");
        }
        // Every order of the same sitting applies to the same snapshots, and the
        // lining is new in New Construction and existing in Furniture in each.
        for steps in [
            [("Existing", "edit"), ("Demolition", "demolish"), ("New Construction", "clad")].as_slice(),
            [("New Construction", "clad"), ("Demolition", "demolish"), ("Existing", "edit")].as_slice(),
            [("Demolition", "demolish"), ("New Construction", "clad"), ("Existing", "edit")].as_slice(),
            [("Furniture", "look"), ("New Construction", "clad"), ("Existing", "edit"), ("Demolition", "demolish")].as_slice(),
        ] {
            let mut t = Session::new();
            run(&mut t, "phase", json!({"name": "Furniture"}));
            let wall_id =
                run(&mut t, "wall", json!({"points": [[0, 0], [8000, 0]], "type": "Exterior - 300mm"}))["ids"][0].as_u64().unwrap();
            let (draft, _) = sitting(steps);
            for c in draft.edited_in_phase_order(&phases) {
                run(&mut t, "wall_composition", json!({"id": wall_id, "phase": c.phase, "layers": c.layers}));
            }
            let applied = wall_of(&t, wall_id);
            assert_eq!(
                applied.compositions.iter().map(|c| c.phase.as_str()).collect::<Vec<_>>(),
                ["Existing", "Demolition", "New Construction"],
                "only the phases edited are written, in phase order: {steps:?}"
            );
            let at = |phase: &str| t.model.wall_layer_statuses_at(&applied, Some(phase));
            assert_eq!(at("Demolition").last(), Some(&LayerStatus::Demolished), "{steps:?}");
            assert_eq!(at("New Construction").last(), Some(&LayerStatus::New), "the lining is new there: {steps:?}");
            assert_eq!(at("Furniture").last(), Some(&LayerStatus::Existing), "and existing after: {steps:?}");
        }
    }

    /// Marking a finish new, and nothing else, is a change Apply writes: the brick
    /// marked in New Construction is still marked on reopening that phase, seeded
    /// unmarked into a later one, and unmarking it alone writes too. Whatever order
    /// the phases are visited in, the mark lands in its own phase.
    #[test]
    fn marking_a_wall_finish_new_alone_survives_apply_and_reopening() {
        use crate::model::{WallComposition, WallCompositionDraft};

        // The build-up as configured: brick over plaster over the concrete structure,
        // on a thickness-only type, snapshot already standing in New Construction.
        let build_up = json!([
            {"function": "finish", "material": "Brick", "thickness": 10},
            {"function": "substrate", "material": "Plaster", "thickness": 20},
            {"function": "structure", "material": "Concrete", "thickness": 200}
        ]);
        let sitting = |s: &mut Session, id: u64, visits: &[&str], mark: bool| {
            let wall = wall_of(s, id);
            let ty = s.model.types.wall[&wall.type_name].clone();
            let phases = s.model.phases.clone();
            let mut draft = WallCompositionDraft::default();
            for phase in visits {
                let mut layers = draft.enter(&wall, &phases, phase, &ty);
                if *phase == "New Construction" {
                    layers.iter_mut().find(|l| l.material == "Brick").unwrap().new = mark;
                }
                draft.leave(WallComposition::new((*phase).into(), layers));
            }
            for c in draft.edited_in_phase_order(&phases) {
                run(s, "wall_composition", json!({"id": id, "phase": c.phase, "layers": c.layers}));
            }
        };
        let shown_brick_new = |s: &Session, id: u64, phase: &str| {
            let wall = wall_of(s, id);
            let ty = s.model.types.wall[&wall.type_name].clone();
            let mut draft = WallCompositionDraft::default();
            draft.enter(&wall, &s.model.phases.clone(), phase, &ty).iter().find(|l| l.material == "Brick").unwrap().new
        };

        for visits in [
            ["New Construction"].as_slice(),
            ["Existing", "Demolition", "New Construction"].as_slice(),
            ["Furniture", "New Construction", "Existing"].as_slice(),
        ] {
            let mut s = Session::new();
            run(&mut s, "phase", json!({"name": "Furniture"}));
            s.model_mut().types.wall.insert(
                "Generic - 200mm".into(),
                crate::model::WallType { thickness: 200.0, layers: Vec::new(), curtain: None, framing: None },
            );
            let id = run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0]], "type": "Generic - 200mm"}))["ids"][0].as_u64().unwrap();
            run(&mut s, "wall_composition", json!({"id": id, "phase": "New Construction", "layers": build_up.clone()}));
            assert!(!shown_brick_new(&s, id, "New Construction"), "unmarked as configured: {visits:?}");
            sitting(&mut s, id, visits, true);
            assert!(shown_brick_new(&s, id, "New Construction"), "the mark stands on reopening: {visits:?}");
            assert!(!shown_brick_new(&s, id, "Furniture"), "seeded unmarked into the later phase: {visits:?}");
            // Unmarking alone is a change too, and writes.
            sitting(&mut s, id, &["New Construction"], false);
            assert!(!shown_brick_new(&s, id, "New Construction"), "unmarked again: {visits:?}");
        }
    }

    /// A lining laid in New Construction is washed in the new-work override in plan
    /// and section and red in 3D, only that layer, and only in its phase: before it
    /// there is no lining to mark, and after it the lining stands as existing work.
    #[test]
    fn a_new_wall_layer_is_shown_red_in_its_phase_only() {
        let mut s = Session::new();
        run(&mut s, "phase", json!({"name": "Furniture"}));
        let wall = run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0]], "type": "Exterior - 300mm"}))["ids"][0].as_u64().unwrap();
        let mut lined = exterior_layers();
        lined.as_array_mut().unwrap().push(json!({"function": "finish", "material": "Ceramic tile", "thickness": 15}));
        run(&mut s, "wall_composition", json!({"id": wall, "phase": "New Construction", "layers": lined}));
        run(
            &mut s,
            "phase_filter",
            json!({"name": "Renovation", "new": "overridden", "existing": "by-category", "demolished": "not-displayed", "temporary": "not-displayed"}),
        );
        let wash = Rgb(241, 201, 198);
        let washed = |s: &Session| {
            owned(&plan(s, 100000), wall).iter().any(|p| matches!(p, crate::render::Prim::Fill { color, .. } if *color == wash))
        };
        run(&mut s, "graphics", json!({"view": 100000, "phase": "Existing", "phase_filter": "Renovation"}));
        assert!(!washed(&s), "the existing plan has no lining");
        run(&mut s, "graphics", json!({"view": 100000, "phase": "New Construction"}));
        assert!(washed(&s), "the renovation plan washes the lining's band");
        run(&mut s, "graphics", json!({"view": 100000, "phase": "Furniture"}));
        assert!(!washed(&s), "after its phase the lining is existing work");

        let section = run(&mut s, "section", json!({"start": [4000, -3000], "end": [4000, 3000]}))["id"].as_u64().unwrap();
        run(&mut s, "graphics", json!({"view": section, "phase": "New Construction", "phase_filter": "Renovation"}));
        let view = crate::render::section_fit(&s.model, section, 1200, 800);
        let d = crate::render::section(&s.model, section, view);
        assert!(
            d.paint_prims()
                .any(|(i, p)| d.owners[i] == Some(wall) && matches!(p, crate::render::Prim::Fill { color, .. } if *color == wash)),
            "the renovation section washes the lining"
        );

        // In 3D only the lining is red: its band, y in [-165, -150].
        run(&mut s, "graphics", json!({"view": "{3D}", "phase": "New Construction", "phase_filter": "Renovation"}));
        let scene = crate::view3d::Scene::new_for_view(&s.model, s.model.default_3d());
        let look = crate::graphics::Look::of_3d(&s.model);
        let red = Rgb(200, 40, 30);
        let facets: Vec<_> = scene.facets(&look).filter(|f| f.owner == wall).collect();
        let red_facets: Vec<_> = facets.iter().filter(|f| f.color == red).collect();
        assert!(!red_facets.is_empty(), "the lining is red in 3D");
        assert!(
            red_facets.iter().all(|f| f.corners.iter().all(|q| (-165.001..=-149.999).contains(&q[1]))),
            "only the lining band is red: {:?}",
            red_facets.iter().flat_map(|f| f.corners.map(|q| q[1])).collect::<Vec<_>>()
        );
    }

    /// A floor layer laid in a phase is new work there and existing after, and a
    /// ceiling's alike, read from the build-up before it where nobody marked it:
    /// ceramic laid over the slab, plaster demolished and laid again like it under
    /// the ceiling, and a finish replaced by one like it with the designer's mark
    /// saying so. No snapshot, and a snapshot as drawn, are existing in every phase.
    #[test]
    fn a_floor_and_ceiling_layer_laid_in_a_phase_is_new_there_and_existing_after() {
        use crate::model::LayerStatus::{Demolished, Existing, New};
        let floor_statuses = |s: &Session, id: u64, phase: &str| {
            let Some(Element::Floor(f)) = s.model.elements.get(id) else { panic!("floor") };
            s.model.floor_layer_statuses_at(f, Some(phase))
        };
        let ceiling_statuses = |s: &Session, id: u64, phase: &str| {
            let Some(Element::Ceiling(c)) = s.model.elements.get(id) else { panic!("ceiling") };
            s.model.ceiling_layer_statuses_at(c, Some(phase))
        };

        let mut s = Session::new();
        run(&mut s, "phase", json!({"name": "Furniture"}));
        let floor = run(&mut s, "floor", json!({"boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "level": "Level 1"}))["id"]
            .as_u64()
            .unwrap();
        let slab = json!([{"function": "structure", "material": "Concrete", "thickness": 200}]);
        for phase in ["Existing", "Demolition", "New Construction", "Furniture"] {
            assert!(floor_statuses(&s, floor, phase).iter().all(|st| *st == Existing), "no snapshot, as today ({phase})");
        }
        run(&mut s, "floor_composition", json!({"id": floor, "phase": "Existing", "layers": slab, "top_offset": 0}));
        assert_eq!(floor_statuses(&s, floor, "Existing"), [Existing], "the floor as drawn is existing work");
        // Ceramic laid over the slab in New Construction is new there, existing after.
        let ceramic = json!([
            {"function": "finish", "material": "Ceramic tile", "thickness": 15},
            {"function": "structure", "material": "Concrete", "thickness": 200}
        ]);
        run(&mut s, "floor_composition", json!({"id": floor, "phase": "New Construction", "layers": ceramic, "top_offset": 15}));
        assert_eq!(floor_statuses(&s, floor, "Demolition"), [Existing], "before the ceramic");
        assert_eq!(floor_statuses(&s, floor, "New Construction"), [New, Existing], "the ceramic is new work, the slab stands");
        assert_eq!(floor_statuses(&s, floor, "Furniture"), [Existing, Existing], "inherited, it stands as existing work");

        // The whole build-up demolished and a new structure created in its place, in
        // the same geometry: gone in between, new where it is created.
        let mut s = Session::new();
        run(&mut s, "phase", json!({"name": "Furniture"}));
        let floor = run(&mut s, "floor", json!({"boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "level": "Level 1"}))["id"]
            .as_u64()
            .unwrap();
        let gone = json!([{"function": "structure", "material": "Concrete", "thickness": 200, "demolished": true}]);
        run(&mut s, "floor_composition", json!({"id": floor, "phase": "Demolition", "layers": gone, "top_offset": 0}));
        assert_eq!(floor_statuses(&s, floor, "Demolition"), [Demolished]);
        let Some(Element::Floor(f)) = s.model.elements.get(floor) else { panic!("floor") };
        assert!(s.model.floor_layers_at(f, Some("New Construction")).is_empty(), "nothing stands to show as pre-existing");
        assert_eq!(s.model.floor_depth_at(f, Some("New Construction")), 0.0);
        let timber = json!([{"function": "structure", "material": "Timber", "thickness": 200}]);
        run(&mut s, "floor_composition", json!({"id": floor, "phase": "New Construction", "layers": timber, "top_offset": 0}));
        assert_eq!(floor_statuses(&s, floor, "New Construction"), [New], "the new structure is new work");
        assert_eq!(floor_statuses(&s, floor, "Furniture"), [Existing], "and existing after");

        // A ceiling lining demolished and laid again like it is new where it is laid
        // again; replaced with no demolition marked, the designer's mark says so.
        let mut s = Session::new();
        run(&mut s, "phase", json!({"name": "Furniture"}));
        let ceiling = run(&mut s, "ceiling", json!({"boundary": [[0, 0], [4000, 0], [4000, 3000], [0, 3000]], "level": "Level 1"}))["id"]
            .as_u64()
            .unwrap();
        let build_up = json!([
            {"function": "structure", "material": "Gypsum board", "thickness": 20},
            {"function": "finish", "material": "Plaster", "thickness": 10}
        ]);
        for phase in ["Existing", "Demolition", "New Construction", "Furniture"] {
            assert!(ceiling_statuses(&s, ceiling, phase).iter().all(|st| *st == Existing), "no snapshot, as today ({phase})");
        }
        run(&mut s, "ceiling_composition", json!({"id": ceiling, "phase": "Existing", "layers": build_up}));
        let mut marked = build_up.clone();
        marked[1]["demolished"] = json!(true);
        run(&mut s, "ceiling_composition", json!({"id": ceiling, "phase": "Demolition", "layers": marked}));
        assert_eq!(ceiling_statuses(&s, ceiling, "Demolition"), [Existing, Demolished]);
        run(&mut s, "ceiling_composition", json!({"id": ceiling, "phase": "New Construction", "layers": build_up}));
        assert_eq!(ceiling_statuses(&s, ceiling, "New Construction"), [Existing, New], "the plaster laid again is new");
        assert_eq!(ceiling_statuses(&s, ceiling, "Furniture"), [Existing, Existing], "and existing after");

        let mut s = Session::new();
        let ceiling = run(&mut s, "ceiling", json!({"boundary": [[0, 0], [4000, 0], [4000, 3000], [0, 3000]], "level": "Level 1"}))["id"]
            .as_u64()
            .unwrap();
        run(&mut s, "ceiling_composition", json!({"id": ceiling, "phase": "Existing", "layers": build_up}));
        let mut remarked = build_up.clone();
        remarked[1]["new"] = json!(true);
        run(&mut s, "ceiling_composition", json!({"id": ceiling, "phase": "New Construction", "layers": remarked}));
        assert_eq!(ceiling_statuses(&s, ceiling, "New Construction"), [Existing, New], "marked new, it is new");
    }

    /// There is no right sequence for configuring a floor's phases, marking new work
    /// included, and the general Apply writes only the phases edited: whichever order
    /// Existing is adjusted, the whole build-up demolished and the new structure
    /// created and marked, the snapshots land the same, a phase merely looked at is
    /// never written, and a mark made in one phase is not seeded into a later one's
    /// list. Marking a finish new alone survives Apply and reopening, floor and
    /// ceiling alike, and unmarking alone writes too.
    #[test]
    fn a_floor_draft_applies_the_phases_edited_in_any_order() {
        use crate::model::{FloorComposition, FloorCompositionDraft, Function, Layer, LayerStatus};

        let mut s = Session::new();
        run(&mut s, "phase", json!({"name": "Furniture"}));
        let id = run(&mut s, "floor", json!({"boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "level": "Level 1"}))["id"]
            .as_u64()
            .unwrap();
        let Some(Element::Floor(floor)) = s.model.elements.get(id) else { panic!("floor") };
        let floor = floor.clone();
        let ty = s.model.types.floor[&floor.type_name].clone();
        let phases = s.model.phases.clone();
        let sitting = |steps: &[(&str, &str)]| {
            let mut draft = FloorCompositionDraft::default();
            let mut shown = Vec::new();
            for (phase, act) in steps {
                let (mut layers, top_offset, framing) = draft.enter(&floor, &phases, phase, &ty);
                shown = layers.clone();
                match *act {
                    "edit" => layers[0].material = "Concrete".into(),
                    "demolish" => {
                        for layer in &mut layers {
                            layer.demolished = true;
                        }
                    }
                    "create" => {
                        layers = vec![Layer {
                            function: Function::Structure,
                            material: "Timber".into(),
                            thickness: 200.0,
                            new: true,
                            ..Default::default()
                        }]
                    }
                    _ => {}
                }
                draft.leave(FloorComposition { phase: (*phase).into(), layers, top_offset, framing });
            }
            (draft, shown)
        };
        // The structure marked new in New Construction is not seeded marked into
        // Furniture, whether Furniture is looked at before or after the marking.
        for steps in [
            [("Demolition", "demolish"), ("New Construction", "create"), ("Furniture", "look")].as_slice(),
            [("Furniture", "look"), ("Demolition", "demolish"), ("New Construction", "create"), ("Furniture", "look")].as_slice(),
        ] {
            let (_, shown) = sitting(steps);
            let timber = shown.iter().find(|l| l.material == "Timber").expect("the new structure stands in Furniture");
            assert!(!timber.new, "the mark belongs to New Construction: {shown:?}");
        }
        // Every order of the same sitting applies to the same snapshots.
        for steps in [
            [("Existing", "edit"), ("Demolition", "demolish"), ("New Construction", "create")].as_slice(),
            [("New Construction", "create"), ("Demolition", "demolish"), ("Existing", "edit")].as_slice(),
            [("Demolition", "demolish"), ("New Construction", "look"), ("New Construction", "create"), ("Existing", "edit")].as_slice(),
            [("Furniture", "look"), ("New Construction", "create"), ("Existing", "edit"), ("Demolition", "demolish")].as_slice(),
        ] {
            let mut t = Session::new();
            run(&mut t, "phase", json!({"name": "Furniture"}));
            let floor_id =
                run(&mut t, "floor", json!({"boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "level": "Level 1"}))["id"]
                    .as_u64()
                    .unwrap();
            let (draft, _) = sitting(steps);
            for c in draft.edited_in_phase_order(&phases) {
                let top_offset = c.top_offset.map_or(json!(null), |v| json!(v));
                run(&mut t, "floor_composition", json!({"id": floor_id, "phase": c.phase, "layers": c.layers, "top_offset": top_offset}));
            }
            let Some(Element::Floor(applied)) = t.model.elements.get(floor_id) else { panic!("floor") };
            assert_eq!(
                applied.compositions.iter().map(|c| c.phase.as_str()).collect::<Vec<_>>(),
                ["Existing", "Demolition", "New Construction"],
                "only the phases edited are written, in phase order: {steps:?}"
            );
            assert_eq!(t.model.floor_layer_statuses_at(applied, Some("New Construction")), [LayerStatus::New], "{steps:?}");
            assert_eq!(t.model.floor_layer_statuses_at(applied, Some("Furniture")), [LayerStatus::Existing], "{steps:?}");
        }

        // Marking a finish new, and nothing else, is a change Apply writes: still
        // marked on reopening that phase, seeded unmarked into a later one, and
        // unmarking it alone writes too. The ceiling's command alike.
        let build_up = json!([
            {"function": "finish", "material": "Ceramic tile", "thickness": 15},
            {"function": "structure", "material": "Concrete", "thickness": 200}
        ]);
        let mut s = Session::new();
        run(&mut s, "phase", json!({"name": "Furniture"}));
        let id = run(&mut s, "floor", json!({"boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "level": "Level 1"}))["id"]
            .as_u64()
            .unwrap();
        run(&mut s, "floor_composition", json!({"id": id, "phase": "New Construction", "layers": build_up, "top_offset": 15}));
        let mut marked = build_up.clone();
        marked[0]["new"] = json!(true);
        run(&mut s, "floor_composition", json!({"id": id, "phase": "New Construction", "layers": marked, "top_offset": 15}));
        let Some(Element::Floor(f)) = s.model.elements.get(id) else { panic!("floor") };
        let ty = s.model.types.floor[&f.type_name].clone();
        assert!(f.seeded_layers(&s.model.phases, "New Construction", &ty)[0].new, "the mark stands on reopening");
        assert!(!f.seeded_layers(&s.model.phases, "Furniture", &ty)[0].new, "seeded unmarked into the later phase");
        run(&mut s, "floor_composition", json!({"id": id, "phase": "New Construction", "layers": build_up, "top_offset": 15}));
        let Some(Element::Floor(f)) = s.model.elements.get(id) else { panic!("floor") };
        assert!(!f.seeded_layers(&s.model.phases, "New Construction", &ty)[0].new, "unmarking alone writes");

        let ceiling = run(&mut s, "ceiling", json!({"boundary": [[0, 0], [4000, 0], [4000, 3000], [0, 3000]], "level": "Level 1"}))["id"]
            .as_u64()
            .unwrap();
        let lining = json!([
            {"function": "structure", "material": "Gypsum board", "thickness": 20},
            {"function": "finish", "material": "Plaster", "thickness": 10}
        ]);
        run(&mut s, "ceiling_composition", json!({"id": ceiling, "phase": "New Construction", "layers": lining}));
        let mut marked = lining.clone();
        marked[1]["new"] = json!(true);
        run(&mut s, "ceiling_composition", json!({"id": ceiling, "phase": "New Construction", "layers": marked}));
        let Some(Element::Ceiling(c)) = s.model.elements.get(ceiling) else { panic!("ceiling") };
        let ty = s.model.types.ceiling[&c.type_name].clone();
        assert!(c.seeded_layers(&s.model.phases, "New Construction", &ty)[1].new, "the ceiling mark stands on reopening");
        assert!(!c.seeded_layers(&s.model.phases, "Furniture", &ty)[1].new, "seeded unmarked into the later phase");
        run(&mut s, "ceiling_composition", json!({"id": ceiling, "phase": "New Construction", "layers": lining}));
        let Some(Element::Ceiling(c)) = s.model.elements.get(ceiling) else { panic!("ceiling") };
        assert!(!c.seeded_layers(&s.model.phases, "New Construction", &ty)[1].new, "unmarking alone writes");
    }

    /// Ceramic laid over a floor in New Construction is washed in the new-work
    /// override in plan and section and red in 3D, only that layer, and only in its
    /// phase; a ceiling lining new in its phase is washed in its reflected plan.
    #[test]
    fn a_new_floor_and_ceiling_layer_is_shown_red_in_its_phase_only() {
        let mut s = Session::new();
        run(&mut s, "phase", json!({"name": "Furniture"}));
        let floor = run(&mut s, "floor", json!({"boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "level": "Level 1"}))["id"]
            .as_u64()
            .unwrap();
        let slab = json!([{"function": "structure", "material": "Concrete", "thickness": 200}]);
        run(&mut s, "floor_composition", json!({"id": floor, "phase": "Existing", "layers": slab, "top_offset": 0}));
        let ceramic = json!([
            {"function": "finish", "material": "Ceramic tile", "thickness": 15},
            {"function": "structure", "material": "Concrete", "thickness": 200}
        ]);
        run(&mut s, "floor_composition", json!({"id": floor, "phase": "New Construction", "layers": ceramic, "top_offset": 15}));
        run(
            &mut s,
            "phase_filter",
            json!({"name": "Renovation", "new": "overridden", "existing": "by-category", "demolished": "not-displayed", "temporary": "not-displayed"}),
        );
        let wash = Rgb(241, 201, 198);
        let washed = |s: &Session, id: u64| {
            owned(&plan(s, 100000), id).iter().any(|p| matches!(p, crate::render::Prim::Fill { color, .. } if *color == wash))
        };
        run(&mut s, "graphics", json!({"view": 100000, "phase": "Existing", "phase_filter": "Renovation"}));
        assert!(!washed(&s, floor), "the existing plan has no ceramic");
        run(&mut s, "graphics", json!({"view": 100000, "phase": "New Construction"}));
        assert!(washed(&s, floor), "the renovation plan washes the ceramic's face");
        run(&mut s, "graphics", json!({"view": 100000, "phase": "Furniture"}));
        assert!(!washed(&s, floor), "after its phase the ceramic is existing work");

        let section = run(&mut s, "section", json!({"start": [-1000, 3000], "end": [9000, 3000]}))["id"].as_u64().unwrap();
        run(&mut s, "graphics", json!({"view": section, "phase": "New Construction", "phase_filter": "Renovation"}));
        let view = crate::render::section_fit(&s.model, section, 1200, 800);
        let d = crate::render::section(&s.model, section, view);
        assert!(
            d.paint_prims()
                .any(|(i, p)| d.owners[i] == Some(floor) && matches!(p, crate::render::Prim::Fill { color, .. } if *color == wash)),
            "the renovation section washes the ceramic band"
        );

        // In 3D only the ceramic is red: the top 15 mm over the slab standing.
        run(&mut s, "graphics", json!({"view": "{3D}", "phase": "New Construction", "phase_filter": "Renovation"}));
        let scene = crate::view3d::Scene::new_for_view(&s.model, s.model.default_3d());
        let look = crate::graphics::Look::of_3d(&s.model);
        let red = Rgb(200, 40, 30);
        let facets: Vec<_> = scene.facets(&look).filter(|f| f.owner == floor).collect();
        let top = facets.iter().map(|f| f.corners.iter().map(|q| q[2]).fold(f64::NEG_INFINITY, f64::max)).fold(f64::NEG_INFINITY, f64::max);
        let red_facets: Vec<_> = facets.iter().filter(|f| f.color == red).collect();
        assert!(!red_facets.is_empty(), "the ceramic is red in 3D");
        assert!(
            red_facets.iter().all(|f| f.corners.iter().all(|q| q[2] >= top - 15.0 - 1e-6)),
            "only the ceramic is red, not the whole floor: {:?}",
            red_facets.iter().flat_map(|f| f.corners.map(|q| q[2])).collect::<Vec<_>>()
        );

        // The ceiling's new lining, in its reflected plan.
        let ceiling = run(&mut s, "ceiling", json!({"boundary": [[0, 0], [4000, 0], [4000, 3000], [0, 3000]], "level": "Level 1"}))["id"]
            .as_u64()
            .unwrap();
        let build_up = json!([
            {"function": "structure", "material": "Gypsum board", "thickness": 20},
            {"function": "finish", "material": "Plaster", "thickness": 10}
        ]);
        let mut marked = build_up.clone();
        marked[1]["demolished"] = json!(true);
        run(&mut s, "ceiling_composition", json!({"id": ceiling, "phase": "Demolition", "layers": marked}));
        run(&mut s, "ceiling_composition", json!({"id": ceiling, "phase": "New Construction", "layers": build_up}));
        run(&mut s, "graphics", json!({"view": 100000, "phase": "New Construction", "phase_filter": "Renovation"}));
        let up = crate::render::ceiling_plan(&s.model, 100000, 800, 600);
        assert!(
            owned(&up, ceiling).iter().any(|p| matches!(p, crate::render::Prim::Fill { color, .. } if *color == wash)),
            "the reflected plan washes the new lining's face"
        );
    }

    /// A hosted door follows the wall's thickness in the view's phase, and a room's area
    /// is measured to the finished face of that phase.
    #[test]
    fn a_door_and_a_room_follow_the_finished_face_of_the_phase() {
        let mut s = Session::new();
        let ids = run(
            &mut s,
            "wall",
            json!({"points": [[0, 0], [0, 3000], [4000, 3000], [4000, 0]], "closed": true, "type": "Exterior - 300mm"}),
        )["ids"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_u64().unwrap())
            .collect::<Vec<_>>();
        let door = run(&mut s, "door", json!({"wall": ids[3], "offset": 2000}))["id"].as_u64().unwrap();
        let room = run(&mut s, "room", json!({"point": [2000, 1500]}))["id"].as_u64().unwrap();
        run(&mut s, "room_area", json!({"at": "finish"}));
        // Every wall gains a 15 mm interior lining, exterior faces fixed: the room loses
        // 15 mm on each side, as the real room does.
        let mut lined = exterior_layers();
        lined.as_array_mut().unwrap().push(json!({"function": "finish", "material": "Ceramic tile", "thickness": 15}));
        for id in &ids {
            run(&mut s, "wall_composition", json!({"id": id, "phase": "New Construction", "layers": lined}));
        }
        let area = |s: &Session, phase: &str| {
            let Some(Element::Room(r)) = s.model.elements.get(room) else { panic!("room") };
            s.model.room_region_in_phase(r, crate::model::RoomArea::Finish, Some(phase)).map(|g| g.area() / 1e6)
        };
        assert_eq!(area(&s, "Existing"), Some(9.99), "(4000 - 300) x (3000 - 300)");
        let after = area(&s, "New Construction").unwrap();
        assert!((after - 3.67 * 2.67).abs() < 0.001, "15 mm of lining each side: {after}");

        // The door stands in the wall as the phase has it: the wall is 315 thick
        // in New Construction and the door's placement centre moves half the
        // lining toward the room, so a family built for that thickness reaches
        // the new interior face. (A project-type door has no family pieces to
        // measure; placement and thickness are what size it.)
        let host = wall_of(&s, ids[3]);
        assert_eq!(s.model.wall_thickness_at(&host, Some("Existing")), 300.0);
        assert_eq!(s.model.wall_thickness_at(&host, Some("New Construction")), 315.0, "the door is sized for the lined wall");
        let centre = |s: &Session, phase: &str| {
            let Some(Element::Door(o)) = s.model.elements.get(door) else { panic!("door") };
            s.model.opening_placement_in_phase(o, Some(phase)).unwrap().insertion[1]
        };
        assert_eq!(centre(&s, "Existing"), 0.0, "centred in the wall as drawn");
        assert_eq!(centre(&s, "New Construction"), 7.5, "the door follows the lining");
    }

    /// Fabio's example house, 26/12/2026: the wall exists in the current phase, is
    /// marked demolished in the demolition phase, and was still there in the renovation
    /// — the wall was not behaving as the floor does. A layer marked demolished stands
    /// in its snapshot's phase, with the override at its real thickness, and does not
    /// stand in the next, whether or not anyone wrote a snapshot there; writing one
    /// there that carries a like layer again is a new finish, and stands. The floor
    /// had the same defect in the same place, and is held to the same rule.
    #[test]
    fn a_demolished_layer_does_not_stand_in_the_next_phase_without_a_new_snapshot() {
        let mut s = Session::new();
        let wall = run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0]], "type": "Exterior - 300mm"}))["ids"][0].as_u64().unwrap();
        let mut marked = exterior_layers();
        marked[3]["demolished"] = json!(true);
        run(&mut s, "wall_composition", json!({"id": wall, "phase": "Demolition", "layers": marked}));
        assert_eq!(faces(&s, wall, "Existing"), (150.0, -150.0), "as drawn");
        assert_eq!(faces(&s, wall, "Demolition"), (150.0, -150.0), "the plaster stands there, marked, at its real thickness");
        assert_eq!(s.model.wall_demolished_layers_at(&wall_of(&s, wall), Some("Demolition")).len(), 1);
        // No snapshot in New Construction: the demolished plaster is gone, the wall
        // thinner on the plaster's side, the core and exterior face unmoved.
        assert_eq!(faces(&s, wall, "New Construction"), (150.0, -140.0), "gone in the renovation, no new snapshot needed");
        assert_eq!(s.model.wall_thickness_at(&wall_of(&s, wall), Some("New Construction")), 290.0);
        assert!(s.model.wall_demolished_layers_at(&wall_of(&s, wall), Some("New Construction")).is_empty());
        assert!(
            s.model.wall_layers_at(&wall_of(&s, wall), Some("New Construction")).iter().all(|l| l.material != "Plaster"),
            "the inherited composition does not carry it"
        );
        // A snapshot written there carrying the plaster again: a new finish, standing.
        run(&mut s, "wall_composition", json!({"id": wall, "phase": "New Construction", "layers": exterior_layers()}));
        assert_eq!(faces(&s, wall, "New Construction"), (150.0, -150.0), "re-laid in the renovation, it stands");

        // The floor alike: ceramic marked demolished, no snapshot after, and the top
        // falls by the ceramic to the concrete.
        let floor = run(&mut s, "floor", json!({"boundary": [[0, 3000], [8000, 3000], [8000, 9000], [0, 9000]], "level": "Level 1"}))["id"]
            .as_u64()
            .unwrap();
        let ceramic = json!([
            {"function": "finish", "material": "Ceramic tile", "thickness": 15},
            {"function": "structure", "material": "Concrete", "thickness": 185}
        ]);
        let marked_ceramic = json!([
            {"function": "finish", "material": "Ceramic tile", "thickness": 15, "demolished": true},
            {"function": "structure", "material": "Concrete", "thickness": 185}
        ]);
        run(&mut s, "floor_composition", json!({"id": floor, "phase": "Existing", "layers": ceramic, "top_offset": 0}));
        run(&mut s, "floor_composition", json!({"id": floor, "phase": "Demolition", "layers": marked_ceramic, "top_offset": 0}));
        let floor_of = |s: &Session| match s.model.elements.get(floor) {
            Some(Element::Floor(f)) => f.clone(),
            _ => panic!("floor"),
        };
        let f = floor_of(&s);
        assert_eq!(s.model.floor_depth_at(&f, Some("Demolition")), 200.0, "at its real thickness there");
        assert_eq!(s.model.floor_demolished_layers_at(&f, Some("Demolition")).len(), 1);
        assert_eq!(s.model.floor_depth_at(&f, Some("New Construction")), 185.0, "gone after, no new snapshot needed");
        assert_eq!(s.model.floor_top_offset_at(&f, Some("New Construction")), -15.0, "the top falls to the concrete");
        assert!(s.model.floor_demolished_layers_at(&f, Some("New Construction")).is_empty());
        assert!(
            s.model.floor_layers_at(&f, Some("New Construction")).iter().all(|l| l.material != "Ceramic tile"),
            "the inherited composition does not carry it"
        );
        run(&mut s, "floor_composition", json!({"id": floor, "phase": "New Construction", "layers": ceramic, "top_offset": 0}));
        let f = floor_of(&s);
        assert_eq!(s.model.floor_depth_at(&f, Some("New Construction")), 200.0, "re-laid in the renovation, it stands");
        assert_eq!(s.model.floor_top_offset_at(&f, Some("New Construction")), 0.0);
    }

    #[test]
    fn wall_snapshots_are_saved_and_an_old_file_reads_without_them() {
        let mut s = Session::new();
        let wall = run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0]], "type": "Exterior - 300mm"}))["ids"][0].as_u64().unwrap();
        let mut lined = exterior_layers();
        lined.as_array_mut().unwrap().push(json!({"function": "finish", "material": "Ceramic tile", "thickness": 15}));
        run(&mut s, "wall_composition", json!({"id": wall, "phase": "New Construction", "layers": lined}));
        let path = std::env::temp_dir().join(format!("bimcraft-wall-phase-{}.bimcraft", std::process::id()));
        run(&mut s, "save", json!({"path": path.to_str().unwrap()}));
        let mut t = Session::new();
        run(&mut t, "open", json!({"path": path.to_str().unwrap()}));
        let _ = std::fs::remove_file(&path);
        assert_eq!(wall_of(&t, wall).compositions, wall_of(&s, wall).compositions);
        assert_eq!(faces(&t, wall, "New Construction"), (150.0, -165.0));

        // A file written by the draft that asked the user to pick an anchor: the field
        // reads, is dropped, and the snapshot resolves with the structure standing —
        // the wall in the place the project drew it, not displaced by its finish.
        let mut drafted: Value = serde_json::from_str(&s.model.to_json().unwrap()).unwrap();
        drafted["elements"][wall.to_string()]["compositions"][0]["anchor"] = json!("location-line");
        let (back, _) = crate::model::Model::read(&drafted.to_string()).unwrap();
        let Some(Element::Wall(w)) = back.elements.get(wall) else { panic!("wall") };
        assert_eq!(crate::walls::faces_in_phase(&back, w, Some("New Construction")), (150.0, -165.0));
        assert!(!back.to_json().unwrap().contains("\"anchor\": \"location-line\""), "never written back");

        // A file of the format before wall snapshots: no compositions field, read as none.
        let mut file: Value = serde_json::from_str(&s.model.to_json().unwrap()).unwrap();
        file["format"] = json!(23);
        file["elements"][wall.to_string()].as_object_mut().unwrap().remove("compositions");
        let (back, _) = crate::model::Model::read(&file.to_string()).unwrap();
        let Some(Element::Wall(w)) = back.elements.get(wall) else { panic!("wall") };
        assert!(w.compositions.is_empty());
    }

    #[test]
    fn a_columns_finish_is_per_side_by_phase_and_the_core_stands() {
        let mut s = Session::new();
        let col = run(&mut s, "structural_column", json!({"at": [0, 0], "level": "Level 1", "height": 3000}))["id"].as_u64().unwrap();
        let e = s.model.elements.get(col).unwrap().clone();
        // No snapshot: exactly the bare member.
        assert!(s.model.member_bands(col, None).is_empty());
        assert_eq!(s.model.column_finished_outline(&e, None), s.model.column_outline(&e));
        let bare = run(&mut s, "quantities", json!({"ids": [col]}));
        assert_eq!(bare["finishes"], json!([]));

        let brick = json!([{"function": "finish", "material": "Brick", "thickness": 20}]);
        let plaster = json!([{"material": "Plaster", "thickness": 30}]);
        run(&mut s, "member_composition", json!({"id": col, "phase": "Existing", "side": "right", "layers": brick}));
        // Inherited forward, and setting another side later keeps the first.
        let read = run(&mut s, "member_composition", json!({"id": col, "phase": "Demolition"}));
        assert_eq!(read["sides"]["right"][0]["material"], json!("Brick"));
        run(&mut s, "member_composition", json!({"id": col, "phase": "New Construction", "side": "back", "layers": plaster}));
        let e = s.model.elements.get(col).unwrap().clone();
        assert_eq!(s.model.member_side_thickness(&e, Some("Existing"), crate::model::MemberSide::Back), 0.0);
        assert_eq!(s.model.member_side_thickness(&e, Some("New Construction"), crate::model::MemberSide::Right), 20.0);
        // The finished outline grows only where clad; the core outline is untouched.
        let finished = s.model.column_finished_outline(&e, Some("New Construction"));
        let (x1, y1) = finished.iter().fold((f64::NEG_INFINITY, f64::NEG_INFINITY), |(x, y), q| (x.max(q.0), y.max(q.1)));
        assert_eq!((x1, y1), (170.0, 180.0));
        // The two sides meet at the corner with no overlap and no gap: together they are
        // exactly the finished rectangle less the core, by the height.
        let volume: f64 = s.model.member_bands(col, Some("New Construction")).iter().map(|b| b.volume()).sum();
        assert!((volume - (320.0 * 330.0 - 300.0 * 300.0) * 3000.0).abs() < 1.0, "{volume}");
        // The face an editor lights while a side is being set: the finished face itself,
        // run to the finished corners, facing out, over the column's height.
        let face = s.model.member_side_face(&e, Some("New Construction"), crate::model::MemberSide::Right).unwrap();
        assert_eq!(face.plan.len(), 2);
        assert!(face.plan.iter().all(|q| q.0 == 170.0), "{:?}", face.plan);
        assert_eq!((face.plan[0].1, face.plan[1].1), (-150.0, 180.0));
        assert_eq!(face.outward, crate::geom::P2(1.0, 0.0));
        assert_eq!(face.quad.len(), 4);
        assert!(face.quad.iter().all(|q| q[0] == 170.0));
        assert_eq!((face.quad[0][2], face.quad[2][2]), (0.0, 3000.0));
        assert!(s.model.member_side_face(&e, None, crate::model::MemberSide::Bottom).is_none());
        // Room bounding follows the finished face.
        let level = s.model.levels()[0].0;
        assert!(s.model.bounding_columns(level).iter().any(|o| crate::geom::area(o).abs() > 100_000.0));
        // The concrete is the core's alone; finishes are their own items per face.
        let q = run(&mut s, "quantities", json!({"ids": [col]}));
        assert_eq!(q["total"]["volume_m3"], bare["total"]["volume_m3"]);
        assert_eq!(q["finishes"].as_array().map(Vec::len), Some(2));
        assert!(q["finishes"].as_array().unwrap().iter().any(|f| f["side"] == json!("right") && f["material"] == json!("Brick")));
        let takeoff = run(&mut s, "takeoff", json!({"categories": ["structuralcolumn"], "by": "layer"}));
        assert!(takeoff["rows"].as_array().unwrap().iter().any(|r| r["side"] == json!("back") && r["material"] == json!("Plaster")));
        // A finish layer never inherits the core's priority strength.
        run(&mut s, "material", json!({"name": "Concrete", "priority": 900}));
        let core = crate::view3d::weave::strength(&s.model, col, &e, None, Some("New Construction")).unwrap();
        let finish = crate::view3d::weave::strength(&s.model, col, &e, Some(0), Some("New Construction")).unwrap();
        assert!(finish < core && finish != crate::priority::CARRIES, "core {core}, finish {finish}");
        // Renaming a phase carries its snapshot; clearing removes it.
        run(&mut s, "phase", json!({"name": "New Construction", "rename": "Renovation"}));
        assert!(s.model.member_compositions(&s.model.elements.get(col).unwrap().clone()).iter().any(|c| c.phase == "Renovation"));
        run(&mut s, "member_composition", json!({"id": col, "phase": "Renovation", "clear": true}));
        let e = s.model.elements.get(col).unwrap().clone();
        assert_eq!(s.model.member_side_thickness(&e, Some("Renovation"), crate::model::MemberSide::Back), 0.0);
    }

    #[test]
    fn a_demolished_finish_stands_in_its_phase_and_is_gone_from_the_next() {
        let mut s = Session::new();
        let col = run(&mut s, "structural_column", json!({"at": [0, 0], "level": "Level 1", "height": 3000}))["id"].as_u64().unwrap();
        let standing = json!([{"function": "finish", "material": "Brick", "thickness": 20}]);
        let coming_down = json!([{"function": "finish", "material": "Brick", "thickness": 20, "demolished": true}]);
        run(&mut s, "member_composition", json!({"id": col, "phase": "Existing", "side": "left", "layers": standing}));
        run(&mut s, "member_composition", json!({"id": col, "phase": "Demolition", "side": "left", "layers": coming_down}));
        let e = s.model.elements.get(col).unwrap().clone();
        assert_eq!(s.model.member_layers_at(&e, Some("Demolition"), crate::model::MemberSide::Left).len(), 1);
        assert!(s.model.member_layers_at(&e, Some("New Construction"), crate::model::MemberSide::Left).is_empty());
        assert!(!s.model.member_clad(&e, Some("New Construction")));
    }

    #[test]
    fn a_held_face_takes_no_finish_until_what_holds_it_is_demolished() {
        let mut s = Session::new();
        let col = run(&mut s, "structural_column", json!({"at": [0, 0], "level": "Level 1", "height": 3000}))["id"].as_u64().unwrap();
        let wall = run(&mut s, "wall", json!({"points": [[150, -2000], [150, 2000]], "level": "Level 1"}))["ids"][0].as_u64().unwrap();
        let layers = json!([{"function": "finish", "material": "Brick", "thickness": 20}]);
        let refused = s.execute("member_composition", &json!({"id": col, "phase": "Existing", "side": "right", "layers": layers}));
        assert!(refused.unwrap_err().contains("held"), "a held face is refused");
        run(&mut s, "modify", json!({"id": wall, "params": {"Phase Demolished": "Demolition"}}));
        // It still stands in its demolition phase, so the face is free only from the next.
        assert!(s.execute("member_composition", &json!({"id": col, "phase": "Demolition", "side": "right", "layers": layers})).is_err());
        run(&mut s, "member_composition", json!({"id": col, "phase": "New Construction", "side": "right", "layers": layers}));
    }

    #[test]
    fn a_finish_stops_at_an_obstacle_and_a_beam_clads_its_four_sides() {
        let mut s = Session::new();
        let col = run(&mut s, "structural_column", json!({"at": [0, 0], "level": "Level 1", "height": 3000}))["id"].as_u64().unwrap();
        run(&mut s, "structural_column", json!({"at": [400, 0], "level": "Level 1", "height": 3000}));
        let thick = json!([{"function": "finish", "material": "Brick", "thickness": 200}]);
        run(&mut s, "member_composition", json!({"id": col, "phase": "Existing", "side": "right", "layers": thick}));
        for band in s.model.member_bands(col, Some("Existing")) {
            for piece in &band.pieces {
                if let crate::member_finish::Piece::Column { ring, .. } = piece {
                    assert!(ring.iter().all(|q| q.0 <= 250.0 + 1e-6), "stops at the neighbour's face: {ring:?}");
                }
            }
        }
        let beam = run(&mut s, "beam", json!({"points": [[0, 5000], [4000, 5000]], "level": "Level 1"}))["ids"][0].as_u64().unwrap();
        let layers = json!([{"function": "finish", "material": "Plaster", "thickness": 15}]);
        // Four sides as a column has, the top among them: standing free here, it
        // takes its finish as the others do.
        run(
            &mut s,
            "member_composition",
            json!({"id": beam, "phase": "New Construction", "sides": {"left": layers, "right": layers, "bottom": layers, "top": layers}}),
        );
        let e = s.model.elements.get(beam).unwrap().clone();
        let (width, depth) = {
            let g = s.model.run_geom(&e).unwrap();
            (g.width, g.depth)
        };
        // The four sides meet at the four corners with no overlap and no gap:
        // together they are exactly the finished section less the core, by the length.
        let volume: f64 = s.model.member_bands(beam, Some("New Construction")).iter().map(|b| b.volume()).sum();
        assert!((volume - ((width + 30.0) * (depth + 30.0) - width * depth) * 4000.0).abs() < 1.0, "{volume}");
        // Each face is its own item, the top's among them; the core's concrete stands.
        let q = run(&mut s, "quantities", json!({"ids": [beam]}));
        assert_eq!(q["finishes"].as_array().map(Vec::len), Some(4));
        assert!(q["finishes"].as_array().unwrap().iter().any(|f| f["side"] == json!("top") && f["material"] == json!("Plaster")));
        let footprint = s.model.beam_finished_footprint(&e, Some("New Construction"));
        let north = footprint.iter().map(|q| q.1).fold(f64::NEG_INFINITY, f64::max);
        assert!((north - (5000.0 + width / 2.0 + 15.0)).abs() < 1e-6, "left is north of a beam running east: {north}");
        assert_eq!(s.model.member_side_thickness(&e, Some("New Construction"), crate::model::MemberSide::Bottom), 15.0);
        assert_eq!(s.model.member_side_thickness(&e, Some("New Construction"), crate::model::MemberSide::Top), 15.0);
        // The faces an editor lights: left is the north face, grown by its finish; the
        // soffit is the footprint in plan and a quad under the beam, facing down; the
        // top is the footprint and a quad over it, facing up.
        let left = s.model.member_side_face(&e, Some("New Construction"), crate::model::MemberSide::Left).unwrap();
        assert!(left.plan.iter().all(|q| (q.1 - north).abs() < 1e-6), "{:?}", left.plan);
        assert_eq!(left.outward, crate::geom::P2(0.0, 1.0));
        let bottom = s.model.member_side_face(&e, Some("New Construction"), crate::model::MemberSide::Bottom).unwrap();
        assert_eq!(bottom.plan.len(), 4);
        assert_eq!(bottom.outward, crate::geom::P2(0.0, 0.0));
        assert!(bottom.quad.iter().all(|q| q[2] == bottom.quad[0][2]));
        let top = s.model.member_side_face(&e, Some("New Construction"), crate::model::MemberSide::Top).unwrap();
        assert_eq!(top.plan.len(), 4);
        assert_eq!(top.outward, crate::geom::P2(0.0, 0.0));
        assert!(top.quad.iter().all(|q| q[2] == bottom.quad[0][2] + depth + 30.0), "{:?}", top.quad);
        assert!(s.model.member_side_face(&e, None, crate::model::MemberSide::Front).is_none());
    }

    /// Which of a beam's four sides is offered a finish is the held-face rule's
    /// to say, on the horizontal faces as on the others: a top against the
    /// floor over it is offered none, a soffit held on a wall is offered none,
    /// and either takes its finish in the phase what holds it is demolished
    /// and the face stands free.
    #[test]
    fn a_beams_held_top_and_held_soffit_take_no_finish_until_freed() {
        let layers = json!([{"function": "finish", "material": "Plaster", "thickness": 15}]);

        // The floor over the beam holds its top; its soffit stands free.
        let mut s = Session::new();
        let beam = run(&mut s, "beam", json!({"points": [[0, 5000], [4000, 5000]], "level": "Level 1"}))["ids"][0].as_u64().unwrap();
        let floor = run(&mut s, "floor", json!({"boundary": [[-500, 4500], [4500, 4500], [4500, 5500], [-500, 5500]], "level": "Level 1"}))
            ["id"]
            .as_u64()
            .unwrap();
        let read = run(&mut s, "member_composition", json!({"id": beam, "phase": "Existing"}));
        assert_eq!(read["held"], json!(["top"]), "the floor holds the top alone: {read}");
        let refused = s.execute("member_composition", &json!({"id": beam, "phase": "Existing", "side": "top", "layers": layers}));
        assert!(refused.unwrap_err().contains("held"), "a held top is refused");
        run(&mut s, "member_composition", json!({"id": beam, "phase": "Existing", "side": "bottom", "layers": layers}));
        run(&mut s, "modify", json!({"id": floor, "params": {"Phase Demolished": "Demolition"}}));
        // It still stands in its demolition phase, so the top is free only from the next.
        assert!(s.execute("member_composition", &json!({"id": beam, "phase": "Demolition", "side": "top", "layers": layers})).is_err());
        run(&mut s, "member_composition", json!({"id": beam, "phase": "New Construction", "side": "top", "layers": layers}));
        let e = s.model.elements.get(beam).unwrap().clone();
        assert_eq!(s.model.member_side_thickness(&e, Some("New Construction"), crate::model::MemberSide::Top), 15.0);

        // The wall under the beam holds its soffit; its top stands free.
        let mut s = Session::new();
        let beam = run(&mut s, "beam", json!({"points": [[0, 9000], [4000, 9000]], "level": "Level 1", "offset": 3000}))["ids"][0]
            .as_u64()
            .unwrap();
        let depth = s.model.run_geom(s.model.elements.get(beam).unwrap()).unwrap().depth;
        let wall = run(&mut s, "wall", json!({"points": [[0, 9000], [4000, 9000]], "level": "Level 1", "height": 3000.0 - depth}))["ids"]
            [0]
        .as_u64()
        .unwrap();
        let read = run(&mut s, "member_composition", json!({"id": beam, "phase": "Existing"}));
        assert_eq!(read["held"], json!(["bottom"]), "the wall holds the soffit alone: {read}");
        let refused = s.execute("member_composition", &json!({"id": beam, "phase": "Existing", "side": "bottom", "layers": layers}));
        assert!(refused.unwrap_err().contains("held"), "a held soffit is refused");
        run(&mut s, "member_composition", json!({"id": beam, "phase": "Existing", "side": "top", "layers": layers}));
        run(&mut s, "modify", json!({"id": wall, "params": {"Phase Demolished": "Demolition"}}));
        assert!(s.execute("member_composition", &json!({"id": beam, "phase": "Demolition", "side": "bottom", "layers": layers})).is_err());
        run(&mut s, "member_composition", json!({"id": beam, "phase": "New Construction", "side": "bottom", "layers": layers}));
        let e = s.model.elements.get(beam).unwrap().clone();
        assert_eq!(s.model.member_side_thickness(&e, Some("New Construction"), crate::model::MemberSide::Bottom), 15.0);
    }

    /// A beam snapshot written before the top was a side — format 81, left and
    /// bottom only — reads as it stands, no migration, its top bare; and a top
    /// finish writes its side's name into the file of format 82.
    #[test]
    fn a_beam_snapshot_of_before_the_top_reads_as_it_stands() {
        let mut s = Session::new();
        let beam = run(&mut s, "beam", json!({"points": [[0, 5000], [4000, 5000]], "level": "Level 1"}))["ids"][0].as_u64().unwrap();
        let layers = json!([{"function": "finish", "material": "Plaster", "thickness": 15}]);
        run(&mut s, "member_composition", json!({"id": beam, "phase": "Existing", "sides": {"left": layers, "bottom": layers}}));
        let mut file: Value = serde_json::from_str(&s.model.to_json().unwrap()).unwrap();
        assert_eq!(file["format"], crate::model::FORMAT);
        file["format"] = json!(81);
        let (back, _) = crate::model::Model::read(&file.to_string()).unwrap();
        let e = back.elements.get(beam).unwrap();
        assert_eq!(back.member_side_thickness(e, Some("Existing"), crate::model::MemberSide::Left), 15.0);
        assert_eq!(back.member_side_thickness(e, Some("Existing"), crate::model::MemberSide::Bottom), 15.0);
        assert_eq!(back.member_side_thickness(e, Some("Existing"), crate::model::MemberSide::Top), 0.0, "no top in the old snapshot");

        run(&mut s, "member_composition", json!({"id": beam, "phase": "New Construction", "side": "top", "layers": layers}));
        let file: Value = serde_json::from_str(&s.model.to_json().unwrap()).unwrap();
        let sides = file["elements"][beam.to_string()]["compositions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["phase"] == json!("New Construction"))
            .and_then(|c| c["sides"].as_array())
            .expect("the New Construction snapshot is written");
        assert!(sides.iter().any(|side| side["side"] == json!("top")), "the top writes its name: {sides:?}");
    }

    /// The top is configured as every side is, in whatever order the phases
    /// and sides are visited: marking its finish new, and nothing else, is a
    /// change Apply writes, still marked on reopening that phase and seeded
    /// unmarked into a later one.
    #[test]
    fn configuring_a_beams_top_in_any_order_lands_the_same() {
        use crate::member_finish::MemberCompositionDraft;
        use crate::model::MemberSide;

        let brick = json!([{"function": "finish", "material": "Brick", "thickness": 20}]);
        let sitting = |s: &mut Session, id: u64, visits: &[(&str, MemberSide)]| {
            let compositions = s.model.member_compositions(s.model.elements.get(id).unwrap()).to_vec();
            let phases = s.model.phases.clone();
            let sides = MemberSide::BEAM;
            let mut draft = MemberCompositionDraft::default();
            for (phase, side) in visits {
                let mut layers = draft.enter(&compositions, &phases, &sides, phase, *side);
                if *phase == "New Construction" && *side == MemberSide::Top {
                    layers.iter_mut().find(|l| l.material == "Brick").unwrap().new = true;
                }
                draft.leave(&sides, phase, *side, layers, false, &[]);
            }
            for (phase, composition) in draft.edited_in_phase_order(&phases) {
                let composition = composition.expect("no clear in this sitting");
                let sides_map: serde_json::Map<String, Value> = sides
                    .iter()
                    .map(|side| {
                        let layers =
                            composition.sides.iter().find(|s| s.side == *side).map(|s| json!(s.layers)).unwrap_or_else(|| json!([]));
                        (side.word().to_string(), layers)
                    })
                    .collect();
                run(s, "member_composition", json!({"id": id, "phase": phase, "sides": sides_map}));
            }
        };
        let shown_brick_new = |s: &Session, id: u64, phase: &str| {
            let compositions = s.model.member_compositions(s.model.elements.get(id).unwrap()).to_vec();
            let mut draft = MemberCompositionDraft::default();
            draft
                .enter(&compositions, &s.model.phases.clone(), &MemberSide::BEAM, phase, MemberSide::Top)
                .iter()
                .find(|l| l.material == "Brick")
                .unwrap()
                .new
        };

        for visits in [
            [("New Construction", MemberSide::Top)].as_slice(),
            [("Existing", MemberSide::Left), ("Demolition", MemberSide::Bottom), ("New Construction", MemberSide::Top)].as_slice(),
            [
                ("Furniture", MemberSide::Top),
                ("New Construction", MemberSide::Right),
                ("New Construction", MemberSide::Top),
                ("Existing", MemberSide::Top),
            ]
            .as_slice(),
        ] {
            let mut s = Session::new();
            run(&mut s, "phase", json!({"name": "Furniture"}));
            let id = run(&mut s, "beam", json!({"points": [[0, 5000], [4000, 5000]], "level": "Level 1"}))["ids"][0].as_u64().unwrap();
            run(&mut s, "member_composition", json!({"id": id, "phase": "Existing", "side": "top", "layers": brick.clone()}));
            run(&mut s, "member_composition", json!({"id": id, "phase": "New Construction", "side": "top", "layers": brick.clone()}));
            assert!(!shown_brick_new(&s, id, "New Construction"), "unmarked as configured: {visits:?}");
            sitting(&mut s, id, visits);
            assert!(shown_brick_new(&s, id, "New Construction"), "the mark stands on reopening: {visits:?}");
            assert!(!shown_brick_new(&s, id, "Furniture"), "seeded unmarked into the later phase: {visits:?}");
            assert_eq!(
                s.model.member_layer_statuses_at(s.model.elements.get(id).unwrap(), Some("New Construction"), MemberSide::Top),
                [crate::model::LayerStatus::New],
                "the top's brick is new work there: {visits:?}"
            );
        }
    }

    #[test]
    fn what_takes_no_finish_in_this_version_says_why() {
        let mut s = Session::new();
        let layers = json!([{"function": "finish", "material": "Brick", "thickness": 20}]);
        let architectural = run(&mut s, "column", json!({"at": [0, 0], "level": "Level 1"}))["id"].as_u64().unwrap();
        let why = s.execute("member_composition", &json!({"id": architectural, "side": "left", "layers": layers})).unwrap_err();
        assert!(why.contains("architectural"), "{why}");
        let footing = run(&mut s, "footing", json!({"at": [3000, 0], "level": "Level 1"}))["id"].as_u64().unwrap();
        assert!(s.execute("member_composition", &json!({"id": footing, "side": "left", "layers": layers})).is_err());
        let col = run(&mut s, "structural_column", json!({"at": [6000, 0], "level": "Level 1", "height": 3000}))["id"].as_u64().unwrap();
        let structure = json!([{"function": "structure", "material": "Concrete", "thickness": 20}]);
        let why = s.execute("member_composition", &json!({"id": col, "side": "left", "layers": structure})).unwrap_err();
        assert!(why.contains("finishes only"), "{why}");
    }

    /// A finish laid on a side in a phase is new work there and existing after, read
    /// from that side's build-up before it where nobody marked it: brick added in New
    /// Construction, plaster demolished in Demolition and laid again like it, and a
    /// finish replaced by one like it with the designer's mark saying so. A member with
    /// no snapshot is bare and existing in every phase, as today.
    #[test]
    fn a_member_finish_laid_in_a_phase_is_new_there_and_existing_after() {
        use crate::model::LayerStatus::{Demolished, Existing, New};
        use crate::model::MemberSide;
        let statuses = |s: &Session, id: u64, phase: &str, side: MemberSide| {
            s.model.member_layer_statuses_at(s.model.elements.get(id).unwrap(), Some(phase), side)
        };

        let mut s = Session::new();
        run(&mut s, "phase", json!({"name": "Furniture"}));
        let col = run(&mut s, "structural_column", json!({"at": [0, 0], "level": "Level 1", "height": 3000}))["id"].as_u64().unwrap();
        for phase in ["Existing", "Demolition", "New Construction", "Furniture"] {
            assert!(statuses(&s, col, phase, MemberSide::Right).is_empty(), "no snapshot, bare as today ({phase})");
        }
        // Brick clad in New Construction is new there, existing in Furniture, and the
        // other sides stay bare throughout.
        let brick = json!([{"function": "finish", "material": "Brick", "thickness": 20}]);
        run(&mut s, "member_composition", json!({"id": col, "phase": "New Construction", "side": "right", "layers": brick}));
        assert!(statuses(&s, col, "Demolition", MemberSide::Right).is_empty(), "before the cladding");
        assert_eq!(statuses(&s, col, "New Construction", MemberSide::Right), [New], "the brick is new work");
        assert_eq!(statuses(&s, col, "Furniture", MemberSide::Right), [Existing], "inherited, it stands as existing work");
        assert!(statuses(&s, col, "New Construction", MemberSide::Left).is_empty(), "the bare side is untouched");

        // Plaster demolished in Demolition and laid again like it in New Construction:
        // new there, though no mark says so.
        let mut s = Session::new();
        let col = run(&mut s, "structural_column", json!({"at": [0, 0], "level": "Level 1", "height": 3000}))["id"].as_u64().unwrap();
        let plaster = json!([{"function": "finish", "material": "Plaster", "thickness": 20}]);
        let coming_down = json!([{"function": "finish", "material": "Plaster", "thickness": 20, "demolished": true}]);
        run(&mut s, "member_composition", json!({"id": col, "phase": "Existing", "side": "front", "layers": plaster.clone()}));
        assert_eq!(
            statuses(&s, col, "Existing", MemberSide::Front),
            [Existing],
            "clad as drawn in the first phase, it is existing work there"
        );
        run(&mut s, "member_composition", json!({"id": col, "phase": "Demolition", "side": "front", "layers": coming_down}));
        assert_eq!(statuses(&s, col, "Demolition", MemberSide::Front), [Demolished]);
        run(&mut s, "member_composition", json!({"id": col, "phase": "New Construction", "side": "front", "layers": plaster}));
        assert_eq!(statuses(&s, col, "New Construction", MemberSide::Front), [New], "the plaster laid again is new");

        // Replaced by one like it with no demolition marked, the build-up cannot tell:
        // unmarked it is existing, and the designer's mark says it is new. The mark is
        // saved with the layer; a file of the format before it reads with no mark.
        let mut s = Session::new();
        let col = run(&mut s, "structural_column", json!({"at": [0, 0], "level": "Level 1", "height": 3000}))["id"].as_u64().unwrap();
        run(&mut s, "member_composition", json!({"id": col, "phase": "Existing", "side": "back", "layers": brick.clone()}));
        run(&mut s, "member_composition", json!({"id": col, "phase": "New Construction", "side": "back", "layers": brick.clone()}));
        assert_eq!(statuses(&s, col, "New Construction", MemberSide::Back), [Existing], "unmarked, the like finish stands");
        let marked = json!([{"function": "finish", "material": "Brick", "thickness": 20, "new": true}]);
        run(&mut s, "member_composition", json!({"id": col, "phase": "New Construction", "side": "back", "layers": marked}));
        assert_eq!(statuses(&s, col, "New Construction", MemberSide::Back), [New], "marked new, it is new");
        let mut file: Value = serde_json::from_str(&s.model.to_json().unwrap()).unwrap();
        assert_eq!(file["format"], crate::model::FORMAT);
        let compositions = file["elements"][col.to_string()]["compositions"].as_array().unwrap();
        let back = compositions
            .iter()
            .find(|c| c["phase"] == json!("New Construction"))
            .and_then(|c| c["sides"].as_array())
            .and_then(|sides| sides.iter().find(|s| s["side"] == json!("back")))
            .expect("the back side's snapshot is written");
        assert_eq!(back["layers"][0]["new"], json!(true));
        file["format"] = json!(80);
        for composition in file["elements"][col.to_string()]["compositions"].as_array_mut().unwrap() {
            for side in composition["sides"].as_array_mut().unwrap() {
                for layer in side["layers"].as_array_mut().unwrap() {
                    layer.as_object_mut().unwrap().remove("new");
                }
            }
        }
        let (back_model, _) = crate::model::Model::read(&file.to_string()).unwrap();
        assert_eq!(
            back_model.member_layer_statuses_at(back_model.elements.get(col).unwrap(), Some("New Construction"), MemberSide::Back),
            [Existing],
            "a file before the mark reads, and the brick stands as existing"
        );
        // A new project draws new work solid red where a filter overrides it; a file
        // that leaves the overrides out — an existing project — opens with none for
        // new work, drawn as it was saved until its designer defines one.
        assert!(s.model.phase_overrides.contains_key(&super::Status::New), "a new project has the new-work override");
        let mut file: Value = serde_json::from_str(&s.model.to_json().unwrap()).unwrap();
        file.as_object_mut().unwrap().remove("phase_overrides");
        let (back_model, _) = crate::model::Model::read(&file.to_string()).unwrap();
        assert!(!back_model.phase_overrides.contains_key(&super::Status::New), "an existing project gains no override by opening");
    }

    /// A new project's override for new work is still there once it is saved and opened again, and a project that opened
    /// without one is saved without one.
    #[test]
    fn a_new_projects_override_for_new_work_is_saved_with_it() {
        let read_back = |s: &Session| crate::model::Model::read(&s.model.to_json().unwrap()).unwrap().0;
        let s = Session::new();
        assert_eq!(read_back(&s).phase_overrides, s.model.phase_overrides, "a new project's");
        let mut old = Session::new();
        old.model_mut().phase_overrides = super::default_overrides();
        assert_eq!(read_back(&old).phase_overrides, super::default_overrides(), "one from before");
    }

    /// The finish of a column and of a beam's side, laid in New Construction, is washed in the new-work override in that phase's
    /// plan, and stands as existing work in the plan of the phase after it.
    #[test]
    fn a_new_member_finish_is_washed_red_in_plan_in_its_phase_only() {
        let mut s = Session::new();
        run(&mut s, "phase", json!({"name": "Furniture"}));
        let layers = json!([{"function": "finish", "material": "Brick", "thickness": 60}]);
        let col = run(&mut s, "structural_column", json!({"at": [0, 0], "level": "Level 1", "height": 3000}))["id"].as_u64().unwrap();
        run(&mut s, "member_composition", json!({"id": col, "phase": "New Construction", "side": "back", "layers": layers}));
        run(
            &mut s,
            "phase_filter",
            json!({"name": "Renovation", "new": "overridden", "existing": "by-category", "demolished": "not-displayed", "temporary": "not-displayed"}),
        );
        let wash = Rgb(241, 201, 198);
        for (phase, new) in [("Existing", false), ("New Construction", true), ("Furniture", false)] {
            run(&mut s, "graphics", json!({"view": 100000, "phase": phase, "phase_filter": "Renovation"}));
            let washed =
                owned(&plan(&s, 100000), col).iter().any(|p| matches!(p, crate::render::Prim::Fill { color, .. } if *color == wash));
            assert_eq!(washed, new, "{phase}");
        }
    }

    /// There is no right sequence for configuring the phases and sides, marking new
    /// work included: whichever order Existing is adjusted, the plaster demolished and
    /// the brick laid and marked, Apply writes the phases edited and the brick is new
    /// in its phase and existing after. A mark made in one phase is not seeded into a
    /// later one's list, whichever is visited first, and a phase merely looked at is
    /// never written.
    #[test]
    fn configuring_a_members_phases_and_sides_in_any_order_lands_the_same() {
        use crate::member_finish::MemberCompositionDraft;
        use crate::model::{Function, Layer, LayerStatus, MemberSide};

        let mut s = Session::new();
        run(&mut s, "phase", json!({"name": "Furniture"}));
        let id = run(&mut s, "structural_column", json!({"at": [0, 0], "level": "Level 1", "height": 3000}))["id"].as_u64().unwrap();
        let plaster = json!([{"function": "finish", "material": "Plaster", "thickness": 20}]);
        run(&mut s, "member_composition", json!({"id": id, "phase": "Existing", "side": "right", "layers": plaster}));
        let compositions = s.model.member_compositions(s.model.elements.get(id).unwrap()).to_vec();
        let phases = s.model.phases.clone();
        let sides = crate::model::MemberSide::COLUMN;
        // Each step visits a phase and side and does one thing there.
        let sitting = |steps: &[(&str, MemberSide, &str)]| {
            let mut draft = MemberCompositionDraft::default();
            let mut shown = Vec::new();
            for (phase, side, act) in steps {
                let mut layers = draft.enter(&compositions, &phases, &sides, phase, *side);
                shown = layers.clone();
                match *act {
                    "edit" => layers[0].thickness = 25.0,
                    "demolish" => layers[0].demolished = true,
                    "clad" => {
                        layers = vec![Layer {
                            function: Function::Finish,
                            material: "Brick".into(),
                            thickness: 20.0,
                            new: true,
                            ..Default::default()
                        }]
                    }
                    _ => {}
                }
                draft.leave(&sides, phase, *side, layers, false, &[]);
            }
            (draft, shown)
        };
        // The brick marked new in New Construction is not seeded marked into
        // Furniture, whether Furniture is looked at before or after the marking.
        for steps in [
            [("New Construction", MemberSide::Right, "clad"), ("Furniture", MemberSide::Right, "look")].as_slice(),
            [
                ("Furniture", MemberSide::Right, "look"),
                ("New Construction", MemberSide::Right, "clad"),
                ("Furniture", MemberSide::Right, "look"),
            ]
            .as_slice(),
            [
                ("Existing", MemberSide::Right, "edit"),
                ("New Construction", MemberSide::Right, "clad"),
                ("Furniture", MemberSide::Right, "look"),
            ]
            .as_slice(),
        ] {
            let (_, shown) = sitting(steps);
            let brick = shown.iter().find(|l| l.material == "Brick").expect("the brick stands in Furniture");
            assert!(!brick.new, "the mark belongs to New Construction: {shown:?}");
        }
        // Every order of the same sitting writes the same phases, and the
        // brick is new in New Construction and existing in Furniture in each.
        for steps in [
            [
                ("Existing", MemberSide::Right, "edit"),
                ("Demolition", MemberSide::Right, "demolish"),
                ("New Construction", MemberSide::Right, "clad"),
            ]
            .as_slice(),
            [
                ("New Construction", MemberSide::Right, "clad"),
                ("Demolition", MemberSide::Right, "demolish"),
                ("Existing", MemberSide::Right, "edit"),
            ]
            .as_slice(),
            [
                ("Demolition", MemberSide::Right, "demolish"),
                ("New Construction", MemberSide::Right, "clad"),
                ("Existing", MemberSide::Right, "edit"),
            ]
            .as_slice(),
            [
                ("Furniture", MemberSide::Left, "look"),
                ("New Construction", MemberSide::Right, "clad"),
                ("Existing", MemberSide::Right, "edit"),
                ("Demolition", MemberSide::Right, "demolish"),
            ]
            .as_slice(),
        ] {
            let mut t = Session::new();
            run(&mut t, "phase", json!({"name": "Furniture"}));
            let col = run(&mut t, "structural_column", json!({"at": [0, 0], "level": "Level 1", "height": 3000}))["id"].as_u64().unwrap();
            run(&mut t, "member_composition", json!({"id": col, "phase": "Existing", "side": "right", "layers": plaster.clone()}));
            let (draft, _) = sitting(steps);
            for (phase, composition) in draft.edited_in_phase_order(&phases) {
                match composition {
                    Some(composition) => {
                        let sides_map: serde_json::Map<String, Value> = sides
                            .iter()
                            .map(|side| {
                                let layers = composition
                                    .sides
                                    .iter()
                                    .find(|s| s.side == *side)
                                    .map(|s| json!(s.layers))
                                    .unwrap_or_else(|| json!([]));
                                (side.word().to_string(), layers)
                            })
                            .collect();
                        run(&mut t, "member_composition", json!({"id": col, "phase": phase, "sides": sides_map}));
                    }
                    None => {
                        run(&mut t, "member_composition", json!({"id": col, "phase": phase, "clear": true}));
                    }
                }
            }
            let applied = t.model.member_compositions(t.model.elements.get(col).unwrap());
            assert_eq!(
                applied.iter().map(|c| c.phase.as_str()).collect::<Vec<_>>(),
                ["Existing", "Demolition", "New Construction"],
                "only the phases edited are written, in phase order: {steps:?}"
            );
            let at = |phase: &str| t.model.member_layer_statuses_at(t.model.elements.get(col).unwrap(), Some(phase), MemberSide::Right);
            assert_eq!(at("Demolition"), [LayerStatus::Demolished], "{steps:?}");
            assert_eq!(at("New Construction"), [LayerStatus::New], "the brick is new there: {steps:?}");
            assert_eq!(at("Furniture"), [LayerStatus::Existing], "and existing after: {steps:?}");
        }
    }

    /// Marking a finish new, and nothing else, is a change Apply writes: the brick
    /// marked in New Construction is still marked on reopening that phase, seeded
    /// unmarked into a later one, and unmarking it alone writes too. And the new
    /// finish is painted by the phase filter in plan and in 3D, the core standing
    /// unmarked beside it.
    #[test]
    fn marking_a_member_finish_new_alone_survives_apply_and_reopening_and_paints() {
        use crate::member_finish::MemberCompositionDraft;
        use crate::model::MemberSide;

        let brick = json!([{"function": "finish", "material": "Brick", "thickness": 20}]);
        let sitting = |s: &mut Session, id: u64, visits: &[&str], mark: bool| {
            let compositions = s.model.member_compositions(s.model.elements.get(id).unwrap()).to_vec();
            let phases = s.model.phases.clone();
            let sides = MemberSide::COLUMN;
            let mut draft = MemberCompositionDraft::default();
            for phase in visits {
                let mut layers = draft.enter(&compositions, &phases, &sides, phase, MemberSide::Right);
                if *phase == "New Construction" {
                    layers.iter_mut().find(|l| l.material == "Brick").unwrap().new = mark;
                }
                draft.leave(&sides, phase, MemberSide::Right, layers, false, &[]);
            }
            for (phase, composition) in draft.edited_in_phase_order(&phases) {
                let composition = composition.expect("no clear in this sitting");
                let sides_map: serde_json::Map<String, Value> = sides
                    .iter()
                    .map(|side| {
                        let layers =
                            composition.sides.iter().find(|s| s.side == *side).map(|s| json!(s.layers)).unwrap_or_else(|| json!([]));
                        (side.word().to_string(), layers)
                    })
                    .collect();
                run(s, "member_composition", json!({"id": id, "phase": phase, "sides": sides_map}));
            }
        };
        let shown_brick_new = |s: &Session, id: u64, phase: &str| {
            let compositions = s.model.member_compositions(s.model.elements.get(id).unwrap()).to_vec();
            let mut draft = MemberCompositionDraft::default();
            draft
                .enter(&compositions, &s.model.phases.clone(), &MemberSide::COLUMN, phase, MemberSide::Right)
                .iter()
                .find(|l| l.material == "Brick")
                .unwrap()
                .new
        };

        for visits in [
            ["New Construction"].as_slice(),
            ["Existing", "Demolition", "New Construction"].as_slice(),
            ["Furniture", "New Construction", "Existing"].as_slice(),
        ] {
            let mut s = Session::new();
            run(&mut s, "phase", json!({"name": "Furniture"}));
            let id = run(&mut s, "structural_column", json!({"at": [0, 0], "level": "Level 1", "height": 3000}))["id"].as_u64().unwrap();
            run(&mut s, "member_composition", json!({"id": id, "phase": "Existing", "side": "right", "layers": brick.clone()}));
            run(&mut s, "member_composition", json!({"id": id, "phase": "New Construction", "side": "right", "layers": brick.clone()}));
            assert!(!shown_brick_new(&s, id, "New Construction"), "unmarked as configured: {visits:?}");
            sitting(&mut s, id, visits, true);
            assert!(shown_brick_new(&s, id, "New Construction"), "the mark stands on reopening: {visits:?}");
            assert!(!shown_brick_new(&s, id, "Furniture"), "seeded unmarked into the later phase: {visits:?}");
            sitting(&mut s, id, &["New Construction"], false);
            assert!(!shown_brick_new(&s, id, "New Construction"), "unmarked again: {visits:?}");
        }

        // Painted by the filter: in plan the new brick's band is washed in the
        // new-work colour, and in 3D its facets take it while the core's do not.
        let mut s = Session::new();
        let id = run(&mut s, "structural_column", json!({"at": [0, 0], "level": "Level 1", "height": 3000}))["id"].as_u64().unwrap();
        run(&mut s, "member_composition", json!({"id": id, "phase": "Existing", "side": "right", "layers": brick.clone()}));
        let marked = json!([{"function": "finish", "material": "Brick", "thickness": 20, "new": true}]);
        run(&mut s, "member_composition", json!({"id": id, "phase": "New Construction", "side": "right", "layers": marked}));
        let red = crate::render::Rgb(200, 40, 30);
        let wash = crate::render::Rgb(((200u16 + 3 * 255) / 4) as u8, ((40u16 + 3 * 255) / 4) as u8, ((30u16 + 3 * 255) / 4) as u8);
        run(
            &mut s,
            "phase_filter",
            json!({"name": "Comparative", "new": "overridden", "existing": "by-category", "demolished": "overridden", "temporary": "overridden"}),
        );
        run(&mut s, "graphics", json!({"view": 100000, "phase": "New Construction", "phase_filter": "Comparative"}));
        let d = plan(&s, 100000);
        assert!(
            owned(&d, id).iter().any(|p| matches!(p, crate::render::Prim::Fill { color, .. } if *color == wash)),
            "the plan washes the new finish in the new-work colour"
        );
        run(&mut s, "graphics", json!({"view": "{3D}", "phase": "New Construction", "phase_filter": "Comparative"}));
        let scene = crate::view3d::Scene::new_for_view(&s.model, s.model.default_3d());
        let look = crate::graphics::Look::of_3d(&s.model);
        let facets: Vec<_> = scene.facets(&look).filter(|f| f.owner == id).collect();
        assert!(facets.iter().any(|f| f.color == red), "the new finish is red in 3D");
        assert!(facets.iter().any(|f| f.color != red), "the core stands unmarked beside it");
    }
}
