//! Truss families: a family of [`Category::Truss`] is the drawing of a truss's webs and nothing else, its `webs`. The roof over
//! a truss gives its outline, and its type what it is cut from; the family says where along it each web's foot and head are.
//!
//! A web's ends hold to the chords, its foot to the bottom one and its head to the top one, each so far along the truss: a number
//! or a formula, as everywhere in a family. How high they are is never said, since it is wherever the chord is there, which is
//! what lets one drawing go under any roof.
//!
//! A web is drawn once, `along` the truss from its start, or in one panel that is laid again and again (`repeat`), from 0 to
//! [`PANEL`] ([`crate::truss::layout`] says where panels go and which way each is turned).
//!
//! Every truss family has four length parameters that a truss sets when it uses the family ([`SPAN`], [`PEAK`], [`HEIGHT`],
//! [`PANEL`]). What the family gives them itself is the truss it is drawn against in the Family Editor.
//!
//! Like a profile, it is never placed, built or drawn by itself: a truss type names it.

use super::*;

pub mod sketch;

use crate::ids::Guid;
use crate::model::{Id, TOL};

/// How long the truss is, from bearing to bearing.
pub const SPAN: &str = bimcraft_i18n::msg!("Span");
/// How far along the truss its top is highest; the middle of the level part where that is level.
pub const PEAK: &str = bimcraft_i18n::msg!("Peak");
/// How high the truss's top is over its bearing.
pub const HEIGHT: &str = bimcraft_i18n::msg!("Height");
/// How long the panel is that a repeated web is being laid in: it differs from one stretch of a truss to the next.
pub const PANEL: &str = bimcraft_i18n::msg!("Panel");

/// What a truss sets, with what a new family is drawn against, mm: a truss of 7.2 m, its peak in the middle and a slope of 6 in 12.
pub const GIVEN: [(&str, f64); 4] = [(SPAN, 7200.0), (PEAK, 3600.0), (HEIGHT, 1800.0), (PANEL, 1800.0)];

/// The most webs a family draws.
pub const MAX_WEBS: usize = 200;

/// A web: how far along its foot is on the bottom chord, and its head on the top one.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Web {
    #[serde(default, skip_serializing_if = "crate::ids::unset")]
    pub id: Id,
    #[serde(default, skip_serializing_if = "Guid::is_nil")]
    pub guid: Guid,
    pub bottom: Expr,
    pub top: Expr,
    /// Laid in every panel, `bottom` and `top` from 0 to [`PANEL`]; else once, from the truss's start.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub repeat: bool,
}

/// What a truss tells its family, mm.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Given {
    pub span: f64,
    pub peak: f64,
    pub height: f64,
    pub panel: f64,
}

/// A web worked out: how far along its foot is and its head, mm.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drawn {
    /// The web it is of.
    pub web: Guid,
    pub bottom: f64,
    pub top: f64,
}

impl Family {
    /// Whether it is a truss family.
    pub fn is_truss(&self) -> bool {
        self.category == Category::Truss
    }

    /// Whether it has a web laid in every panel (`repeat`), or one drawn once.
    pub fn has_webs(&self, repeat: bool) -> bool {
        self.webs.iter().any(|w| w.repeat == repeat)
    }

    /// Where its webs that are laid in every panel (`repeat`), or its others, go for its type `type_name` in a truss of these sizes,
    /// and why each that can't be worked out isn't there. Refused where nothing of it can be: a type it hasn't, a parameter's formula
    /// that gives no value.
    pub fn webs_drawn(&self, type_name: &str, given: Given, repeat: bool) -> Result<(Vec<Drawn>, Vec<String>), String> {
        let seeds = [(SPAN, given.span), (PEAK, given.peak), (HEIGHT, given.height), (PANEL, given.panel)];
        let seeds = seeds.into_iter().map(|(n, v)| (n.to_string(), Val::Number(v))).collect();
        let values = self.values_seeded(type_name, &BTreeMap::new(), DEFAULT_WALL, &seeds)?;
        Ok(self.webs_for(&values, repeat))
    }

    /// [`Family::webs_drawn`] for worked-out `values`: the Family Editor's, whose truss is the one it is drawn against.
    pub fn webs_for(&self, values: &BTreeMap<String, Val>, repeat: bool) -> (Vec<Drawn>, Vec<String>) {
        let (name, of) = if repeat { (PANEL, "panel") } else { (SPAN, "truss") };
        let Some(Val::Number(long)) = values.get(name) else { return (Vec::new(), vec![format!("it has no length `{name}`")]) };
        let long = *long;
        let mut read = HashMap::new();
        let (mut out, mut wrong) = (Vec::new(), Vec::new());
        for (i, w) in self.webs.iter().enumerate().filter(|(_, w)| w.repeat == repeat) {
            let foot = number(&w.bottom, values, &mut read);
            let head = number(&w.top, values, &mut read);
            let on = |what: &str, at: Result<f64, String>| {
                let at = at.map_err(|why| format!("web {}'s {what}: {why}", i + 1))?;
                if !at.is_finite() || !(-TOL..=long + TOL).contains(&at) {
                    return Err(format!("web {}'s {what}: {at:.0} mm along is off its {of} of {long:.0} mm", i + 1));
                }
                Ok(at.clamp(0.0, long))
            };
            match on("foot", foot).and_then(|bottom| Ok((bottom, on("head", head)?))) {
                Ok((bottom, top)) => out.push(Drawn { web: w.guid, bottom, top }),
                Err(why) => wrong.push(why),
            }
        }
        (out, wrong)
    }

    /// Why its webs can't be, if they can't: a truss family has them, the four lengths a truss sets and nothing a component has;
    /// any other family has none.
    pub(super) fn check_webs(&self) -> Result<(), String> {
        if !self.is_truss() {
            return if self.webs.is_empty() { Ok(()) } else { Err("only a truss family (`category: truss`) has `webs`".into()) };
        }
        for (what, present) in [
            ("forms", !self.forms.is_empty()),
            ("connectors", !self.connectors.is_empty()),
            ("nested_instances", !self.nested_instances.is_empty()),
            ("adaptive", self.adaptive.is_some()),
            ("operation", self.operation.is_some()),
            ("work_plane_based", self.work_plane_based),
            ("default_elevation", self.default_elevation != 0.0),
            ("cut_with_voids_when_loaded", self.cut_with_voids_when_loaded),
        ] {
            if present {
                return Err(format!("a truss family is the drawing of a truss's webs alone: it has no `{what}`; draw them as `webs`"));
            }
        }
        if let Some(i) = self.symbols.iter().position(|y| y.text.is_none()) {
            return Err(format!("symbol {} is a line or an area: a truss family's lines are its `webs`, and its symbols notes", i + 1));
        }
        for (name, _) in GIVEN {
            match self.parameters.iter().find(|p| p.name == name) {
                None => {
                    return Err(format!(
                        "a truss sets its family's lengths `{SPAN}`, `{PEAK}`, `{HEIGHT}` and `{PANEL}`; it has no parameter `{name}`"
                    ));
                }
                Some(p) if p.kind != Kind::Length || p.formula.is_some() || p.reporting => {
                    return Err(format!("`{name}` is a length with no formula: the truss sets it"));
                }
                Some(_) => {}
            }
        }
        // What a truss keeps of its family ([`crate::truss`]) holds no dimension.
        if let Some(p) = self.parameters.iter().find(|p| p.reporting) {
            return Err(format!("`{}` reads a dimension: a truss family's webs go by its lengths, not by what is drawn", p.name));
        }
        if self.webs.len() > MAX_WEBS {
            return Err(format!("it has {} webs, more than {MAX_WEBS}", self.webs.len()));
        }
        for t in self.types.keys() {
            let values = self.values(t, &BTreeMap::new()).map_err(|e| format!("type `{t}`: {e}"))?;
            if sketch::Sample::of(&values).is_none() {
                return Err(format!(
                    "type `{t}`: the truss it is drawn on needs `{SPAN}`, `{HEIGHT}` and `{PANEL}` over 0, and `{PEAK}` from 0 to `{SPAN}`"
                ));
            }
            for repeat in [false, true] {
                if let Some(why) = self.webs_for(&values, repeat).1.first() {
                    return Err(format!("type `{t}`: {why}"));
                }
            }
        }
        Ok(())
    }
}

/// The parameters every truss family has, as the `family` command takes them.
pub fn parameters() -> serde_json::Value {
    GIVEN.iter().map(|(name, value)| serde_json::json!({"name": name, "kind": "length", "value": value})).collect()
}

/// A new truss family: the four lengths a truss sets, one type and no web yet.
pub fn template() -> Family {
    let parameters = serde_json::from_value(parameters()).unwrap_or_default();
    Family {
        category: Category::Truss,
        parameters,
        types: BTreeMap::from([("Standard".to_string(), BTreeMap::new())]),
        ..Family::default()
    }
}
