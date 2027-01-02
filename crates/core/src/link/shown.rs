//! How a view shows its links, as Visibility/Graphics' Linked Models tab sets it: each link's type, and each of its instances,
//! shown or not, in halftone, as an underlay, and by the host view's settings or by its own.
//!
//! A link a view says nothing of is drawn as the project's own elements are. What is said of a type is said of every instance
//! of it; an instance adds its own to that, and its display settings, where it has any, go in place of its type's.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::graphics::{self, Graphics, MAX_ENTRIES, Override};
use crate::ids::{Guid, Id};
use crate::model::{Element, Model};

/// What a view says of its links.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Links {
    /// By link type, its name.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub types: BTreeMap<String, LinkLook>,
    /// By link, an instance, its GUID.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub instances: BTreeMap<Guid, LinkLook>,
}

/// What a view says of a link's type or of one instance.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LinkLook {
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub halftone: bool,
    /// In halftone, and in plans, sections and elevations under everything the project draws.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub underlay: bool,
    /// Its display settings; none, a type's are the host view's and an instance's are its type's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display: Option<Display>,
}

impl LinkLook {
    pub fn is_empty(&self) -> bool {
        *self == LinkLook::default()
    }
}

/// Whose settings a link is displayed by.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum By {
    #[default]
    HostView,
    Custom,
}

/// A link's display settings. What is set for `custom` stays when `by` goes back to the host view, and says nothing meanwhile.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Display {
    pub by: By,
    /// Its model categories' overrides, in place of the host view's; none, the host view's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<BTreeMap<String, Override>>,
    /// Its imported categories', the same way.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub imported: Option<BTreeMap<String, Override>>,
    /// The host view's filters are not applied to it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub no_filters: bool,
}

impl Display {
    /// The overrides it holds, in use or not.
    fn overrides(&self) -> impl Iterator<Item = (&String, &Override)> {
        self.model.iter().flatten().chain(self.imported.iter().flatten())
    }
}

/// Whether `category` is one a link's own model categories may override, its point clouds among them: a whole category, as the parts of one (a curtain
/// wall's panels, a stair's treads) show in a view for every element alike.
pub fn model_category(category: &str) -> bool {
    graphics::MODEL.contains(&category) || graphics::SCANS.contains(&category)
}

/// Whether `category` is one a link's own imported categories may override.
pub fn imported_category(category: &str) -> bool {
    graphics::IMPORTED.contains(&category)
}

impl Links {
    pub fn is_empty(&self) -> bool {
        self.types.is_empty() && self.instances.is_empty()
    }

    /// Every override it holds, to rename what they name.
    pub(crate) fn overrides_mut(&mut self) -> impl Iterator<Item = &mut Override> {
        self.types
            .values_mut()
            .chain(self.instances.values_mut())
            .filter_map(|l| l.display.as_mut())
            .flat_map(|d| d.model.iter_mut().flat_map(|m| m.values_mut()).chain(d.imported.iter_mut().flat_map(|m| m.values_mut())))
    }

    /// Whether it is sound in `m`: the types and links there are, and overrides of categories a link draws.
    pub fn check(&self, m: &Model) -> Result<(), String> {
        if self.types.len() > MAX_ENTRIES || self.instances.len() > MAX_ENTRIES {
            return Err(format!("it says how more than {MAX_ENTRIES} links show"));
        }
        for (name, look) in &self.types {
            if !m.link_types.contains_key(name) {
                return Err(format!("there's no link type `{name}`: `links` lists them"));
            }
            look.check(m, &format!("link type `{name}`"))?;
        }
        for (g, look) in &self.instances {
            if !matches!(m.elements.get(*g), Some(Element::Link(_))) {
                return Err(format!("{} isn't a link", m.shown(*g)));
            }
            look.check(m, &format!("link {}", m.shown(*g)))?;
        }
        Ok(())
    }

    /// What it says of links that are gone, and of types gone with them, dropped.
    pub(crate) fn forget(&mut self, types: &[String], instances: &BTreeSet<Guid>) {
        self.types.retain(|n, _| !types.contains(n));
        self.instances.retain(|g, _| !instances.contains(g));
    }
}

impl LinkLook {
    fn check(&self, m: &Model, who: &str) -> Result<(), String> {
        let Some(d) = &self.display else { return Ok(()) };
        for (map, allowed, what) in
            [(&d.model, model_category as fn(&str) -> bool, "model"), (&d.imported, imported_category as fn(&str) -> bool, "imported")]
        {
            if let Some(c) = map.iter().flat_map(|m| m.keys()).find(|c| !allowed(c)) {
                return Err(format!("{who}: `{c}` isn't one of the {what} categories a link's own display settings override"));
            }
        }
        for (c, o) in d.overrides() {
            o.check(&format!("{who}, category `{c}`"))?;
            o.check_patterns(m)?;
        }
        Ok(())
    }
}

/// What a view comes to for one link: what a [`graphics::Look`] draws its elements by.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Rule {
    pub hidden: bool,
    /// Halftone or underlay: drawn lighter.
    pub faded: bool,
    pub underlay: bool,
    /// The view's graphics with the link's own categories in place of its; none, the view's as they are.
    pub graphics: Option<Graphics>,
}

/// The rule of each link of `m` that resolved graphics `g` say anything of, by the link's id.
pub(crate) fn rules(m: &Model, g: &Graphics) -> BTreeMap<Id, Rule> {
    if g.links.is_empty() {
        return BTreeMap::new();
    }
    let none = LinkLook::default();
    m.lookup()
        .rare("link")
        .filter_map(|id| {
            let Some(Element::Link(l)) = m.elements.get(id) else { return None };
            let of_type = g.links.types.get(&l.type_name).unwrap_or(&none);
            let own = m.elements.guid(id).and_then(|k| g.links.instances.get(&k)).unwrap_or(&none);
            let display = own.display.as_ref().or(of_type.display.as_ref()).filter(|d| d.by == By::Custom);
            let underlay = of_type.underlay || own.underlay;
            let rule = Rule {
                hidden: of_type.hidden || own.hidden,
                faded: underlay || of_type.halftone || own.halftone,
                underlay,
                graphics: display.map(|d| displayed(g, d)),
            };
            Some((id, rule))
        })
        .collect()
}

/// Graphics `g` as a link of display settings `d` is drawn by them.
fn displayed(g: &Graphics, d: &Display) -> Graphics {
    let mut out = g.clone();
    // `component` speaks for every family category at once: with the link's own, none of it is the host's.
    let of_model = |c: &str| model_category(c) || c == graphics::COMPONENT;
    for (own, mine) in [(&d.model, &of_model as &dyn Fn(&str) -> bool), (&d.imported, &imported_category)] {
        if let Some(own) = own {
            out.categories.retain(|c, _| !mine(c));
            out.categories.extend(own.iter().map(|(c, o)| (c.clone(), o.clone())));
        }
    }
    if d.no_filters {
        out.filters.clear();
    }
    out
}
