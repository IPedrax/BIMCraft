//! Subcategories a family defines, as drafting tools have them: a part of its category with a name and pens, a colour and a
//! line pattern of its own (Lighting Fixtures > Lens), which its symbols are drawn in and a view hides and restyles apart
//! from the rest, as it does a category's built-in ones ([`crate::graphics::SUBCATEGORIES`]).
//!
//! A family holds its own ([`FamilySubcategory`], `subcategories`); a project holds the ones its families brought
//! ([`Subcategory`], `Model::subcategories`), each by its key, `category:name` in lower case ([`key`]), with its style
//! among the project's Object Styles. When a family is loaded or reloaded its subcategories merge into the project's
//! ([`Model::merge_subcategories`]): one the project has of that category, by name in any case, keeps the project's style;
//! one it hasn't is added with the family's. So two families naming the same subcategory share it, and Object Styles,
//! Visibility/Graphics, filters and view templates treat it as a built-in one.

use std::collections::BTreeSet;
use std::sync::{Mutex, OnceLock};

use serde::{Deserialize, Serialize};

use crate::graphics::{COMPONENTS, Dash};
use crate::model::Model;
use crate::pen::{MAX_PEN, Pen};
use crate::styles::ObjectStyle;

/// The most subcategories a family defines, and a project holds.
pub const MAX_FAMILY: usize = 64;
pub const MAX_PROJECT: usize = 1024;
/// The longest name of one, characters.
pub const MAX_NAME: usize = 100;

/// A subcategory a family defines: its name, and the pens, colour and line pattern it starts with in a project that hasn't
/// got it (none of a pen: its category's).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FamilySubcategory {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub projection: Option<Pen>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cut: Option<Pen>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<[u8; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern: Option<Dash>,
}

impl FamilySubcategory {
    /// Its style, over `base`, its category's: a pen it doesn't give is the category's; its colour and pattern its own.
    pub fn style(&self, base: ObjectStyle) -> ObjectStyle {
        ObjectStyle {
            projection: self.projection.unwrap_or(base.projection),
            cut: self.cut.unwrap_or(base.cut),
            color: self.color,
            pattern: self.pattern,
        }
    }
}

/// A subcategory a project has from its families: its category's key and its name, as the first family that brought it
/// spelled it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Subcategory {
    pub category: String,
    pub name: String,
}

impl Subcategory {
    /// Its key, as views and Object Styles hold it.
    pub fn key(&self) -> String {
        key(&self.category, &self.name)
    }
}

/// The key of a family's subcategory `name` of category `category` (`lighting:lens`): the name trimmed and in lower case,
/// so a name in any case is the same one.
pub fn key(category: &str, name: &str) -> String {
    format!("{category}:{}", name.trim().to_lowercase())
}

/// The category a family's subcategory's key is of, when it is one: a family's category, a door's or a window's.
pub fn parent(key: &str) -> Option<&str> {
    let (category, name) = key.split_once(':')?;
    (!name.is_empty() && (COMPONENTS.contains(&category) || category == "door" || category == "window")).then_some(category)
}

/// `key` as a string that lives as long as the program, as the built-in subcategories' keys do, so a drawing tags what it
/// draws with one as it does with those. Each key is kept once: there are as many as the subcategories families name.
pub fn intern(key: &str) -> &'static str {
    static KEPT: OnceLock<Mutex<BTreeSet<&'static str>>> = OnceLock::new();
    let mut kept = KEPT.get_or_init(Default::default).lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(k) = kept.get(key) {
        return k;
    }
    let k: &'static str = Box::leak(key.to_string().into_boxed_str());
    kept.insert(k);
    k
}

/// An error saying what to fix, unless `name` is a subcategory's: one line, 1 to [`MAX_NAME`] characters.
pub fn name_ok(who: &str, name: &str) -> Result<(), String> {
    if name.trim().is_empty() || name.chars().count() > MAX_NAME || name.chars().any(char::is_control) {
        let shown: String = name.chars().take(40).collect();
        return Err(format!("{who}: a subcategory's name `{shown}` is one line of 1 to {MAX_NAME} characters"));
    }
    Ok(())
}

/// An error saying what to fix, unless `subs`, a family's of category `category`, are sound: named, each name once in any
/// case and none of the category's built-in ones, pens that are pens, and no more than [`MAX_FAMILY`].
pub fn check_family(category: &str, subs: &[FamilySubcategory]) -> Result<(), String> {
    if subs.len() > MAX_FAMILY {
        return Err(format!("it defines {} subcategories; a family defines up to {MAX_FAMILY}", subs.len()));
    }
    let mut seen = BTreeSet::new();
    for s in subs {
        let who = format!("subcategory `{}`", s.name.chars().take(40).collect::<String>());
        name_ok(&who, &s.name)?;
        if crate::graphics::subcategories(category).any(|b| b.name.eq_ignore_ascii_case(s.name.trim())) {
            return Err(format!("{who}: its category has one of that name already; a symbol names it as it is"));
        }
        if !seen.insert(s.name.trim().to_lowercase()) {
            return Err(format!("{who}: it is defined twice; a subcategory's name is one in any case"));
        }
        for (what, p) in [("projection", s.projection), ("cut", s.cut)] {
            if let Some(p) = p
                && !p.is_valid()
            {
                return Err(format!("{who} {what}: a line weight is a pen, 0 (a hairline) to {MAX_PEN}, not {}", p.0));
            }
        }
    }
    Ok(())
}

/// Each subcategory family `f` defines, with its nested families' (theirs under their own categories), as (category, the
/// subcategory).
fn defined(f: &crate::family::Family, out: &mut Vec<(&'static str, FamilySubcategory)>) {
    let category = f.category.graphics_category();
    out.extend(f.subcategories.iter().map(|s| (category, s.clone())));
    for n in &f.nested {
        defined(&n.family, out);
    }
}

impl Model {
    /// The project's subcategory of key `key`, when it has it.
    pub fn subcategory(&self, key: &str) -> Option<&Subcategory> {
        let category = parent(key)?;
        self.subcategories.iter().find(|s| s.category == category && s.key() == key)
    }

    /// The project's subcategories of category `category`, each with its key, in the order it has them.
    pub fn subcategories_of<'a>(&'a self, category: &'a str) -> impl Iterator<Item = (&'static str, &'a Subcategory)> + 'a {
        self.subcategories.iter().filter(move |s| s.category == category).map(|s| (intern(&s.key()), s))
    }

    /// The subcategories its families define that it hasn't got yet, each once, with the style each starts with: the first
    /// family's, by family name, that defines it.
    fn unmerged(&self) -> Vec<(Subcategory, ObjectStyle)> {
        let mut out: Vec<(Subcategory, ObjectStyle)> = Vec::new();
        let mut all = Vec::new();
        for f in self.families.values() {
            defined(f, &mut all);
        }
        for (category, s) in all {
            let k = key(category, &s.name);
            if self.subcategory(&k).is_some() || out.iter().any(|(o, _)| o.key() == k) {
                continue;
            }
            let style = s.style(self.object_style(category));
            out.push((Subcategory { category: category.to_string(), name: s.name.trim().to_string() }, style));
        }
        out
    }

    /// Whether a family defines a subcategory the project hasn't got: one loaded or reloaded since it merged them.
    pub(crate) fn subcategories_unmerged(&self) -> bool {
        self.families.values().any(|f| {
            let mut all = Vec::new();
            defined(f, &mut all);
            all.iter().any(|(c, s)| self.subcategory(&key(c, &s.name)).is_none())
        })
    }

    /// Its families' subcategories merged into its own: each it hasn't got of that category, by name in any case, added
    /// with the style the family gives it (kept in Object Styles where it isn't its category's); one it has keeps its own,
    /// as the project set it. Up to [`MAX_PROJECT`]: the rest draw in their category until some are purged.
    pub fn merge_subcategories(&mut self) {
        for (sub, style) in self.unmerged() {
            if self.subcategories.len() >= MAX_PROJECT {
                break;
            }
            let k = sub.key();
            self.subcategories.push(sub);
            if style == self.object_style(&k) {
                self.object_styles.remove(&k);
            } else {
                self.object_styles.insert(k, style);
            }
        }
    }

    /// An error saying what to fix, unless its subcategories are sound: of a family's category or a door's or a window's,
    /// named, each once in any case and none a built-in one's name, and no more than [`MAX_PROJECT`].
    pub(crate) fn check_subcategories(&self) -> Result<(), String> {
        if self.subcategories.len() > MAX_PROJECT {
            return Err(format!("it holds {} subcategories; a project holds up to {MAX_PROJECT}", self.subcategories.len()));
        }
        let mut seen = BTreeSet::new();
        for s in &self.subcategories {
            let who = format!("subcategory `{}` of `{}`", s.name.chars().take(40).collect::<String>(), s.category);
            name_ok(&who, &s.name)?;
            if parent(&s.key()).is_none() {
                return Err(format!("{who}: a family's category, a door's or a window's has subcategories of a family's"));
            }
            if crate::graphics::subcategories(&s.category).any(|b| b.name.eq_ignore_ascii_case(s.name.trim())) {
                return Err(format!("{who}: its category has one of that name already"));
            }
            if !seen.insert(s.key()) {
                return Err(format!("{who}: it is there twice"));
            }
        }
        Ok(())
    }
}
