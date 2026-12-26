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
//!
//! A subcategory's line pattern is named, as a line style's is: a family's names one of the family's own line patterns
//! (`Family::line_patterns`, which its template starts it with), a project's style one of the project's. A family loaded
//! brings the patterns it uses that the project hasn't got by name ([`Model::merge_line_patterns`]); one of a name the
//! project has keeps the project's definition, as a subcategory keeps the project's style, and one it doesn't use stays out.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, OnceLock};

use serde::{Deserialize, Serialize};

use crate::graphics::COMPONENTS;
use crate::lines::LinePattern;
use crate::model::Model;
use crate::pen::{MAX_PEN, Pen};
use crate::site::season::CANOPY;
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
    /// One of its family's line patterns, by name (none: solid).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern: Option<String>,
}

impl FamilySubcategory {
    /// Its style, over `base`, its category's: a pen it doesn't give is the category's; its colour and pattern its own.
    pub fn style(&self, base: ObjectStyle) -> ObjectStyle {
        ObjectStyle {
            projection: self.projection.unwrap_or(base.projection),
            cut: self.cut.unwrap_or(base.cut),
            color: self.color,
            pattern: self.pattern.clone(),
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

/// Project categories that accept a family's own Object Styles rows: those of components, and the building's own that
/// families are placed as.
pub fn supports(category: &str) -> bool {
    COMPONENTS.contains(&category) || ["door", "window", "column", "structuralcolumn", "beam"].contains(&category)
}

/// The category a family's subcategory's key is of, when it is one ([`supports`]).
pub fn parent(key: &str) -> Option<&str> {
    let (category, name) = key.split_once(':')?;
    (!name.is_empty() && supports(category)).then_some(category)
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

/// The first tag a 3D solid of a family's form drawn in a subcategory carries ([`tag`]): those below are a stair's and a
/// railing's parts ([`crate::graphics::StairPart::tag`]).
pub const FIRST_TAG: u8 = 16;

/// The tag a 3D solid of a form drawn in subcategory `key` carries, so a view that hides that subcategory leaves it out: one
/// for each key, kept for the program's life as [`intern`] keeps the keys. Past those from [`FIRST_TAG`] to a plant's canopy
/// ([`CANOPY`]), 0: drawn with its element, whatever the view says of its subcategory.
pub fn tag(key: &'static str) -> u8 {
    let mut tagged = tags().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let at = match tagged.iter().position(|k| *k == key) {
        Some(at) => at,
        None if tagged.len() < usize::from(CANOPY - FIRST_TAG) => {
            tagged.push(key);
            tagged.len() - 1
        }
        None => return 0,
    };
    u8::try_from(at).ok().and_then(|at| at.checked_add(FIRST_TAG)).unwrap_or(0)
}

/// The subcategory key a solid tagged `tag` is drawn in ([`tag`]); none for any other tag.
pub fn of_tag(tag: u8) -> Option<&'static str> {
    let at = usize::from(tag.checked_sub(FIRST_TAG)?);
    tags().lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(at).copied()
}

fn tags() -> &'static Mutex<Vec<&'static str>> {
    static TAGGED: OnceLock<Mutex<Vec<&'static str>>> = OnceLock::new();
    TAGGED.get_or_init(Default::default)
}

/// An error saying what to fix, unless `name` is a subcategory's: one line, 1 to [`MAX_NAME`] characters.
pub fn name_ok(who: &str, name: &str) -> Result<(), String> {
    if name.trim().is_empty() || name.chars().count() > MAX_NAME || name.chars().any(char::is_control) {
        let shown: String = name.chars().take(40).collect();
        return Err(format!("{who}: a subcategory's name `{shown}` is one line of 1 to {MAX_NAME} characters"));
    }
    Ok(())
}

/// Object Styles reserves Solid for a line without a pattern. Other names must fit its single-line picker.
pub fn pattern_name_ok(name: &str) -> Result<(), String> {
    if name.trim().is_empty() || name.trim() != name || name.chars().count() > MAX_NAME || name.chars().any(char::is_control) {
        let shown: String = name.chars().take(40).collect();
        return Err(format!("line pattern `{shown}`: a name is one line of 1 to {MAX_NAME} characters, with no spaces round it"));
    }
    if name.eq_ignore_ascii_case(crate::lines::SOLID) {
        return Err(format!("line pattern `{name}`: {} is a line with no pattern; name it another way", crate::lines::SOLID));
    }
    Ok(())
}

/// An error saying what to fix, unless `subs`, a family's of category `category`, are sound: named, each name once in any
/// case and none of the category's built-in ones, pens that are pens, a line pattern that is one of `patterns`, the
/// family's, and no more than [`MAX_FAMILY`].
pub fn check_family(category: &str, subs: &[FamilySubcategory], patterns: &BTreeMap<String, LinePattern>) -> Result<(), String> {
    if subs.len() > MAX_FAMILY {
        return Err(format!("it defines {} subcategories; a family defines up to {MAX_FAMILY}", subs.len()));
    }
    if !subs.is_empty() && !supports(category) {
        return Err(format!("the `{category}` category does not support custom subcategories"));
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
        if let Some(p) = &s.pattern {
            pattern_name_ok(p)?;
            if patterns.contains_key(p) {
                continue;
            }
            let shown: String = p.chars().take(40).collect();
            let there: Vec<&str> = patterns.keys().filter(|n| pattern_name_ok(n).is_ok()).map(String::as_str).take(12).collect();
            return Err(format!(
                "{who} pattern: the family has no line pattern `{shown}`; it has {}{}{}",
                crate::lines::SOLID,
                if there.is_empty() { "" } else { " and " },
                there.join(", ")
            ));
        }
    }
    Ok(())
}

/// Each subcategory family `f` defines, with its nested families' (theirs under their own categories), as (category, the
/// subcategory, the line pattern it names as the family that defines it has it).
fn defined<'a>(f: &'a crate::family::Family, out: &mut Vec<(&'static str, &'a FamilySubcategory, Option<&'a LinePattern>)>) {
    let category = f.category.graphics_category();
    out.extend(f.subcategories.iter().map(|s| (category, s, s.pattern.as_ref().and_then(|p| f.line_patterns.get(p)))));
    for n in &f.nested {
        defined(&n.family, out);
    }
}

/// Patterns named by the subcategories of `f` and its nested families. A name resolves first in the parent, then in
/// its children. Patterns used by line styles are handled by [`crate::family::styles::bring_in`].
pub fn used_patterns(f: &crate::family::Family) -> BTreeMap<&str, &LinePattern> {
    let mut out: BTreeMap<&str, &LinePattern> = BTreeMap::new();
    fn walk<'a>(f: &'a crate::family::Family, out: &mut BTreeMap<&'a str, &'a LinePattern>) {
        for name in f.subcategories.iter().filter_map(|s| s.pattern.as_deref()) {
            if let Some(p) = f.line_patterns.get(name) {
                out.entry(name).or_insert(p);
            }
        }
        for n in &f.nested {
            walk(&n.family, out);
        }
    }
    walk(f, &mut out);
    out
}

impl Model {
    /// The project's subcategory of key `key`, when it has it.
    pub fn subcategory(&self, key: &str) -> Option<&Subcategory> {
        let category = parent(key)?;
        self.subcategories.iter().find(|s| s.category == category && s.key() == key)
    }

    /// The project's subcategories of category `category`, each with its key, in the order it has them.
    pub fn subcategories_of<'a>(&'a self, category: &'a str) -> impl Iterator<Item = (String, &'a Subcategory)> + 'a {
        self.subcategories.iter().filter(move |s| s.category == category).map(|s| (s.key(), s))
    }

    /// The subcategories its families define that it hasn't got yet, each once, with the style each starts with (the first
    /// family's, by family name, that defines it) and the definition of the line pattern that style names, as that family
    /// has it.
    fn unmerged(&self) -> Vec<(Subcategory, ObjectStyle, Option<LinePattern>)> {
        let mut out: Vec<(Subcategory, ObjectStyle, Option<LinePattern>)> = Vec::new();
        let mut all = Vec::new();
        for f in self.families.values() {
            defined(f, &mut all);
        }
        for (category, s, pattern) in all {
            let k = key(category, &s.name);
            if self.subcategory(&k).is_some() || out.iter().any(|(o, ..)| o.key() == k) {
                continue;
            }
            let style = s.style(self.object_style(category));
            out.push((Subcategory { category: category.to_string(), name: s.name.trim().to_string() }, style, pattern.cloned()));
        }
        out
    }

    /// Whether a family defines a subcategory the project hasn't got: one loaded or reloaded since it merged them.
    pub(crate) fn subcategories_unmerged(&self) -> bool {
        self.families.values().any(|f| {
            let mut all = Vec::new();
            defined(f, &mut all);
            all.iter().any(|(c, s, _)| self.subcategory(&key(c, &s.name)).is_none())
        })
    }

    /// The line patterns family `f` uses ([`used_patterns`]), its nested families' too, merged into the project's by name:
    /// each it hasn't got is added as the family has it; one it has keeps the project's definition. One the family carries
    /// and doesn't use never comes, so a pattern the project deleted stays deleted, and a template's names don't sit beside
    /// the project's own. Whether any was added.
    pub fn merge_line_patterns(&mut self, f: &crate::family::Family) -> bool {
        let mut added = false;
        for (name, p) in used_patterns(f) {
            if !self.line_patterns.contains_key(name) {
                self.line_patterns.insert(name.to_string(), p.clone());
                added = true;
            }
        }
        added
    }

    /// Its families' subcategories merged into its own: each it hasn't got of that category, by name in any case, added
    /// with the style the family gives it (kept in Object Styles where it isn't its category's); one it has keeps its own,
    /// as the project set it. Up to [`MAX_PROJECT`]: the rest draw in their category until some are purged. A line pattern
    /// a style added names that the project hasn't got comes with it, as the family has it, so nothing it draws with is
    /// lost; one the project has keeps the project's definition.
    pub fn merge_subcategories(&mut self) {
        for (sub, style, pattern) in self.unmerged() {
            if self.subcategories.len() >= MAX_PROJECT {
                break;
            }
            let k = sub.key();
            if let (Some(name), Some(p)) = (&style.pattern, pattern)
                && !self.line_patterns.contains_key(name)
            {
                self.line_patterns.insert(name.clone(), p);
            }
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

#[cfg(test)]
mod tests {
    use super::{CANOPY, FIRST_TAG, intern, of_tag, tag};
    use crate::site::season;

    #[test]
    fn a_subcategorys_solids_and_a_plants_canopy_never_share_a_part() {
        for (k, name) in ["one", "two", "three"].iter().enumerate() {
            let key = intern(&format!("casework:never shared {name}"));
            let of = tag(key);
            assert!((FIRST_TAG..CANOPY).contains(&of), "{key} is {of}");
            assert_eq!(of_tag(of), Some(key));
            // The canopies of a planting area's mix, the first and the last there may be.
            for at in [k, 200] {
                let canopy = season::part(Some("Leaf"), "Leaf", at);
                assert!(canopy >= CANOPY && of_tag(canopy).is_none(), "canopy {at} is {canopy}");
            }
        }
        // A stair's and a railing's parts are below both.
        assert_eq!(season::part(Some("Leaf"), "Bark", 0), 0);
    }
}
