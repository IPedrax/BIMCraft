//! A family's own line styles, line patterns, fill patterns and filled region types, as Revit's family carries its own: what
//! its symbols are drawn in goes with it, in its file and into a project. Loaded (the `family` command), the ones its symbols
//! use come into the project, and the patterns those name; a name the project has already keeps the project's, and where the
//! family's differs a warning says the project's is used ([`bring_in`]). The Family Editor draws a family in its own
//! ([`lay_over`]), so what it shows is what the family carries.

use std::collections::{BTreeMap, BTreeSet};

use super::Family;
use crate::lines::{LineStyle, SOLID};
use crate::model::Model;

/// The most entries of each kind a family carries.
pub const MAX_ENTRIES: usize = 256;

/// What a family's symbols name: the line styles of its lines and arcs, the filled region types of its annotation fills,
/// and the fill patterns of a component's fills.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Used {
    pub line_styles: BTreeSet<String>,
    pub region_types: BTreeSet<String>,
    pub fill_patterns: BTreeSet<String>,
}

impl Family {
    /// What its symbols name, own or not.
    pub fn used_styles(&self) -> Used {
        let mut u = Used::default();
        for s in &self.symbols {
            if let Some(style) = &s.style {
                u.line_styles.insert(style.clone());
            }
            if let Some(f) = &s.fill {
                if let Some(t) = &f.type_name {
                    u.region_types.insert(t.clone());
                }
                if let Some(p) = &f.pattern {
                    u.fill_patterns.insert(p.clone());
                }
            }
        }
        u
    }

    /// The names [`Family::used_styles`] gives and project text types, including nested families' references.
    pub(crate) fn style_refs_mut(&mut self, f: &mut dyn FnMut(&crate::library::Kind, &mut String)) {
        use crate::library::Kind;
        for s in &mut self.symbols {
            s.style.iter_mut().for_each(|n| f(&Kind::LineStyle, n));
            if let Some(name) = s.text.as_mut().and_then(|label| label.text_type.as_mut())
                && !self.text_types.contains_key(name.as_str())
            {
                f(&Kind::TextType, name);
            }
            if let Some(fill) = &mut s.fill {
                fill.type_name.iter_mut().for_each(|n| f(&Kind::FilledRegionType, n));
                fill.pattern.iter_mut().for_each(|n| f(&Kind::FillPattern, n));
            }
        }
        for n in &mut self.nested {
            n.family.style_refs_mut(f);
        }
    }

    /// Whether what it carries is sound: at most [`MAX_ENTRIES`] of each kind, each named and sound as a project's is. A
    /// style's pattern, or a region type's, that it doesn't carry is the project's, which the project's check reads once it
    /// is loaded.
    pub fn check_styles(&self) -> Result<(), String> {
        let counts = [
            ("line styles", self.line_styles.len()),
            ("line patterns", self.line_patterns.len()),
            ("fill patterns", self.fill_patterns.len()),
            ("filled region types", self.region_types.len()),
        ];
        for (what, n) in counts {
            if n > MAX_ENTRIES {
                return Err(format!("it carries {n} {what}; a family carries at most {MAX_ENTRIES}"));
            }
        }
        let names =
            self.line_styles.keys().chain(self.line_patterns.keys()).chain(self.fill_patterns.keys()).chain(self.region_types.keys());
        for n in names {
            if n.trim().is_empty() || n.chars().count() > crate::model::MAX_TEXT {
                return Err(format!("`{n}`: a style's name is 1 to {} characters", crate::model::MAX_TEXT));
            }
        }
        if self.line_patterns.contains_key(SOLID) {
            return Err(format!("`{SOLID}` is a line with no pattern; a pattern of its own is named otherwise"));
        }
        for (n, p) in &self.line_patterns {
            p.check(n)?;
        }
        for (n, s) in &self.line_styles {
            // Its pen and colour here; a pattern it doesn't carry is checked in the project.
            let own = s.pattern.as_ref().is_none_or(|p| self.line_patterns.contains_key(p));
            let alone = LineStyle { pattern: if own { s.pattern.clone() } else { None }, ..s.clone() };
            alone.check(n, &self.line_patterns)?;
        }
        for (n, p) in &self.fill_patterns {
            p.check(n)?;
        }
        Ok(())
    }
}

/// What the family named `name` (and `others`, the shared families it brings) carries that its symbols use, put into `m`:
/// each line style, filled region type and fill pattern the project hasn't, and the patterns those name; one the project has
/// stays the project's. The warnings, one for each the family's own differs from the project's.
pub fn bring_in(m: &mut Model, name: &str, families: &[&Family]) -> Vec<String> {
    let mut warnings = Vec::new();
    let mut said = BTreeSet::new();
    for f in families {
        let used = f.used_styles();
        let mut line_patterns: BTreeSet<String> = BTreeSet::new();
        let mut fill_patterns: BTreeSet<String> = used.fill_patterns.clone();
        for n in &used.line_styles {
            if let Some(brought) = take(&mut m.line_styles, &f.line_styles, n, "line style", name, &mut said, &mut warnings) {
                line_patterns.extend(brought.pattern.clone());
            }
        }
        for n in &used.region_types {
            if let Some(brought) = take(&mut m.region_types, &f.region_types, n, "filled region type", name, &mut said, &mut warnings) {
                fill_patterns.extend(brought.foreground.clone());
                fill_patterns.extend(brought.background.clone());
            }
        }
        for n in line_patterns.iter().filter(|p| p.as_str() != SOLID) {
            take(&mut m.line_patterns, &f.line_patterns, n, "line pattern", name, &mut said, &mut warnings);
        }
        for n in &fill_patterns {
            take(&mut m.fill_patterns, &f.fill_patterns, n, "fill pattern", name, &mut said, &mut warnings);
        }
    }
    warnings
}

/// Entry `n` of the family's `own` into the project's `project`: put in, and given back, where the project hasn't it; kept
/// the project's where it has, a warning in `warnings` where the family's differs (once for each, `said`).
#[allow(clippy::too_many_arguments)]
fn take<T: Clone + PartialEq>(
    project: &mut BTreeMap<String, T>,
    own: &BTreeMap<String, T>,
    n: &str,
    what: &str,
    family: &str,
    said: &mut BTreeSet<String>,
    warnings: &mut Vec<String>,
) -> Option<T> {
    let theirs = own.get(n)?;
    match project.get(n) {
        Some(ours) => {
            if ours != theirs && said.insert(format!("{what}: {n}")) {
                warnings.push(format!(
                    "{what} `{n}`: the project has one of that name, which family `{family}` is drawn in; the family's own differs and isn't used"
                ));
            }
            None
        }
        None => {
            project.insert(n.to_string(), theirs.clone());
            Some(theirs.clone())
        }
    }
}

/// Everything family `f` carries laid over `m`'s, its own taking the place of the project's of the same name: the Family
/// Editor's picture of it, drawn in what it carries.
pub fn lay_over(m: &mut Model, f: &Family) {
    m.line_patterns.extend(f.line_patterns.iter().map(|(k, v)| (k.clone(), v.clone())));
    m.line_styles.extend(f.line_styles.iter().map(|(k, v)| (k.clone(), v.clone())));
    m.fill_patterns.extend(f.fill_patterns.iter().map(|(k, v)| (k.clone(), v.clone())));
    m.region_types.extend(f.region_types.iter().map(|(k, v)| (k.clone(), v.clone())));
}

/// Family `f` given a copy of each style its symbols use that it doesn't carry and the project `m` has, and of the patterns
/// those and its own styles name: what a family keeps of the project's when it is saved or loaded from the Family Editor, so
/// it carries what it is drawn in, and what its Line Styles and Fill Patterns dialogs open on. Whether it took any.
pub fn keep_used(f: &mut Family, m: &Model) -> bool {
    let before = (f.line_styles.len(), f.line_patterns.len(), f.fill_patterns.len(), f.region_types.len());
    let used = f.used_styles();
    // The patterns its own styles and region types name, used or not.
    let mut line_patterns: BTreeSet<String> = f.line_styles.values().filter_map(|s| s.pattern.clone()).collect();
    let mut fill_patterns = used.fill_patterns.clone();
    for t in f.region_types.values() {
        fill_patterns.extend(t.foreground.clone());
        fill_patterns.extend(t.background.clone());
    }
    for n in &used.line_styles {
        if let Some(s) = f.line_styles.get(n).or_else(|| m.line_styles.get(n)).cloned() {
            line_patterns.extend(s.pattern.clone());
            f.line_styles.entry(n.clone()).or_insert(s);
        }
    }
    for n in &used.region_types {
        if let Some(t) = f.region_types.get(n).or_else(|| m.region_types.get(n)).cloned() {
            fill_patterns.extend(t.foreground.clone());
            fill_patterns.extend(t.background.clone());
            f.region_types.entry(n.clone()).or_insert(t);
        }
    }
    for n in line_patterns.iter().filter(|p| p.as_str() != SOLID) {
        if let Some(p) = m.line_patterns.get(n).filter(|_| !f.line_patterns.contains_key(n)) {
            f.line_patterns.insert(n.clone(), p.clone());
        }
    }
    for n in &fill_patterns {
        if let Some(p) = m.fill_patterns.get(n).filter(|_| !f.fill_patterns.contains_key(n)) {
            f.fill_patterns.insert(n.clone(), p.clone());
        }
    }
    before != (f.line_styles.len(), f.line_patterns.len(), f.fill_patterns.len(), f.region_types.len())
}
