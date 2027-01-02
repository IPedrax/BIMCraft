//! Object Styles, as Revit's Manage > Object Styles: the pen each model category draws its lines in, where a view cuts it
//! and where it sees it beyond the cut, in every view of the project. A view's Visibility/Graphics overrides them.
//!
//! A drawing marks the lines that are its category's with [`BY_CATEGORY`], and [`Model::object_style`] gives the pen once
//! the drawing knows who owns each line; the rest of an element's lines (a wall's layers, a door's jambs, a stair's walk
//! line) keep their own.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::graphics::{COMPONENT, COMPONENTS, CURTAIN_PARTS, MODEL};
use crate::model::{Element, Model};
use crate::pen::{MAX_PEN, Pen};

/// The pen a drawing draws a line in that is its category's, cut or in projection as the line's part is: not a pen a file
/// or a command can give (past [`MAX_PEN`]), only a mark for [`Model::object_style`] to replace.
pub(crate) const BY_CATEGORY: Pen = Pen(u8::MAX);
/// [`BY_CATEGORY`] for a line with a colour of its own (a family symbol given one, a faint line below the cut): its pen and
/// its line pattern are its category's, its colour stays whatever it is, ink too. The mark is carried on the line, so a
/// colour is never told apart from the ink by its value.
pub(crate) const BY_CATEGORY_OWN_COLOUR: Pen = Pen(u8::MAX - 1);

/// Whether `pen` is one of the marks [`Model::object_style`] replaces: [`BY_CATEGORY`] or [`BY_CATEGORY_OWN_COLOUR`].
pub(crate) fn by_category(pen: Pen) -> bool {
    pen == BY_CATEGORY || pen == BY_CATEGORY_OWN_COLOUR
}

/// A category's pens: its lines in projection, and where a view cuts it; and the colour and the line pattern its lines are
/// drawn in (none: ink, and solid). A line given a colour of its own (a family symbol's) keeps it. The pattern is one of the
/// project's line patterns by name ([`Model::line_patterns`]), as a line style's is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ObjectStyle {
    pub projection: Pen,
    pub cut: Pen,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<[u8; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern: Option<String>,
}

impl ObjectStyle {
    /// Pens `projection` and `cut`, in ink and solid.
    pub const fn pens(projection: Pen, cut: Pen) -> ObjectStyle {
        ObjectStyle { projection, cut, color: None, pattern: None }
    }
}

/// What a project's categories start with, ours: what's cut, [`Pen::CUT`], and what's seen, [`Pen::PROJECTION`]; a door's
/// and a window's cut, which is their leaf and frame, [`Pen::MEDIUM`], as is a railing seen; a mass, outlined where it's cut
/// as where it's seen, [`Pen::PROJECTION`] both.
pub fn default_of(category: &str) -> ObjectStyle {
    match category {
        "propertyline" => ObjectStyle::pens(Pen::MEDIUM, Pen::MEDIUM),
        // An area's outline is what its plan is read for: heavier than the building behind it.
        "arealine" => ObjectStyle::pens(Pen::HEAVY, Pen::HEAVY),
        "mass" => ObjectStyle::pens(Pen::PROJECTION, Pen::PROJECTION),
        "door" | "window" => ObjectStyle::pens(Pen::PROJECTION, Pen::MEDIUM),
        "railing" => ObjectStyle::pens(Pen::MEDIUM, Pen::CUT),
        // Glass cut is drawn thin: it's what a mullion stands out from.
        "curtainpanel" => ObjectStyle::pens(Pen::PROJECTION, Pen::PROJECTION),
        _ => ObjectStyle::pens(Pen::PROJECTION, Pen::CUT),
    }
}

impl ObjectStyle {
    /// An error saying what to fix, unless both are pens and its line pattern, if any, is one of `patterns`.
    pub fn check(&self, category: &str, patterns: &BTreeMap<String, crate::lines::LinePattern>) -> Result<(), String> {
        for (what, p) in [("projection", self.projection), ("cut", self.cut)] {
            if !p.is_valid() {
                return Err(format!("object style `{category}` {what}: a line weight is a pen, 0 (a hairline) to {MAX_PEN}, not {}", p.0));
            }
        }
        if let Some(p) = &self.pattern
            && !patterns.contains_key(p)
        {
            let shown: String = p.chars().take(40).collect();
            let there: Vec<&str> = patterns.keys().map(String::as_str).take(12).collect();
            return Err(format!(
                "object style `{category}` pattern: there's no line pattern `{shown}`; there are {} and {}",
                crate::lines::SOLID,
                there.join(", ")
            ));
        }
        Ok(())
    }
}

/// An error saying what to fix, unless `category` is one Object Styles has: a model category views draw, or `component`, which
/// stands for every family category that has none of its own.
pub fn known(category: &str) -> Result<(), String> {
    if MODEL.contains(&category) || CURTAIN_PARTS.contains(&category) || category == COMPONENT || model_sub(category).is_some() {
        Ok(())
    } else {
        Err(format!(
            "`{category}` isn't a model category; Object Styles has: {} (and `{COMPONENT}`, for every family category, and the \
             subcategories {})",
            MODEL.join(", "),
            model_subs().collect::<Vec<_>>().join(", ")
        ))
    }
}

/// Whether `category` is one a technical standard may own: a model category Object Styles has, or an annotation category a
/// standard's title block and heads draw. The Object Styles command still takes model categories only.
pub fn known_standard(category: &str) -> Result<(), String> {
    if crate::graphics::ANNOTATION.contains(&category) { Ok(()) } else { known(category) }
}

/// What `category` draws in when `styles` hold nothing of its own: for a family category, what `component` says of them all
/// (a project from before the rows were split holds only that), else what a category starts with.
pub fn inherited(styles: &BTreeMap<String, ObjectStyle>, category: &str) -> ObjectStyle {
    // A subcategory draws in its category's pens until it has its own: a built-in one, or a family's.
    if let Some(parent) = model_sub(category).map(|s| s.parent).or_else(|| crate::subcategory::parent(category)) {
        return styles.get(parent).cloned().unwrap_or_else(|| inherited(styles, parent));
    }
    match styles.get(COMPONENT) {
        Some(all) if COMPONENTS.contains(&category) => all.clone(),
        _ => default_of(category),
    }
}

/// The categories whose subcategories Object Styles has rows for, each drawing in its category's pens until it has its own:
/// a door's and a window's (Doors > Opening), a railing's parts (Railings > Posts), a toposolid's contours (Toposolids >
/// Primary Contours). Rooms' are left as they were, Room Separation Lines a kind of element of its own.
const STYLED_SUBS: [&str; 6] = ["door", "window", "railing", "toposolid", "toposurface", "planting"];

/// The subcategory `key` is, when Object Styles has a row for it ([`STYLED_SUBS`]).
pub fn model_sub(key: &str) -> Option<&'static crate::graphics::Sub> {
    crate::graphics::sub(key).filter(|s| STYLED_SUBS.contains(&s.parent))
}

/// The keys of the subcategories Object Styles has rows for, in order.
pub fn model_subs() -> impl Iterator<Item = &'static str> {
    // One that is a category too (creepers, a kind of element) has its row there.
    crate::graphics::SUBCATEGORIES.iter().filter(|s| STYLED_SUBS.contains(&s.parent) && !MODEL.contains(&s.key)).map(|s| s.key)
}

/// An error saying what to fix, unless `category` is one of `m`'s Object Styles rows: [`known`], or a subcategory one of
/// its families brought ([`crate::subcategory`]).
pub fn known_in(m: &Model, category: &str) -> Result<(), String> {
    if m.subcategory(category).is_some() { Ok(()) } else { known(category) }
}

impl Model {
    /// The pens `category` draws in: the project's own, or what it starts with (a family category: what `component` says).
    pub fn object_style(&self, category: &str) -> ObjectStyle {
        self.object_styles.get(category).cloned().unwrap_or_else(|| inherited(&self.object_styles, category))
    }

    /// The pens element `e` draws in: those of its category, a component's those of its family's.
    pub fn object_style_of(&self, e: &Element) -> ObjectStyle {
        self.object_style(crate::graphics::category_of(self, e))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Session;
    use crate::render::{Drawing, Part, Prim, View};
    use serde_json::json;

    /// The widest solid line `id` draws of its `part` in `d`.
    fn widest(d: &Drawing, id: crate::model::Id, part: Part) -> f32 {
        (d.prims.iter().zip(&d.owners).zip(&d.parts))
            .filter_map(|((p, o), q)| match p {
                Prim::Line { width, dash: None, .. } if *o == Some(id) && *q == part => Some(*width),
                _ => None,
            })
            .fold(0.0, f32::max)
    }

    #[test]
    fn object_styles_are_the_projects_pens_by_category_saved_and_undone() {
        let mut s = Session::new();
        // Asking says each model category's, and changes nothing.
        let r = s.execute("object_styles", &json!({})).unwrap();
        assert_eq!(r["categories"].as_array().map(Vec::len), Some(MODEL.len() + model_subs().count() + CURTAIN_PARTS.len()));
        assert_eq!(r["categories"][0], json!({"category": "wall", "projection": 4, "cut": 10, "own": false}));
        assert!(s.history().is_empty());
        // Given, by category, a pen or both, in one undo step.
        s.execute("object_styles", &json!({"categories": {"wall": {"cut": 12}, "door": {"projection": 2, "cut": 5}}})).unwrap();
        assert_eq!(s.history(), ["Object Styles"]);
        assert_eq!(s.model.object_style("wall"), ObjectStyle::pens(Pen(4), Pen(12)));
        assert_eq!(s.model.object_style("door"), ObjectStyle::pens(Pen(2), Pen(5)));
        // Saved with the project and read back.
        let (m, _) = Model::read(&s.model.to_json().unwrap()).unwrap();
        assert_eq!(m.object_styles, s.model.object_styles);
        // Given back what it starts with, a category is the project's start again: nothing of its own to keep.
        s.execute("object_styles", &json!({"categories": {"wall": {"cut": 10}}})).unwrap();
        assert_eq!(s.model.object_styles.keys().collect::<Vec<_>>(), ["door"]);
        s.execute("undo", &json!({})).unwrap();
        assert_eq!(s.model.object_style("wall").cut, Pen(12));
        s.execute("object_styles", &json!({"reset": true})).unwrap();
        assert!(s.model.object_styles.is_empty());
        // What isn't an object style is refused, saying why, and changes nothing.
        s.execute("object_styles", &json!({"categories": {"floor": {"cut": 9}}})).unwrap();
        let before = s.model.clone();
        for (p, says) in [
            (json!({"categories": {"grid": {"cut": 3}}}), "isn't a model category"),
            (json!({"categories": {"walls": {"cut": 3}}}), "Object Styles has: wall"),
            (json!({"categories": {"wall": {"cut": 17}}}), "0 (a hairline) to 16"),
            (json!({"categories": {"wall": {"cut": 2.5}}}), "whole number"),
            (json!({"categories": {"wall": {"colour": 3}}}), "colour"),
            (json!({"categories": ["wall"]}), "categories"),
            (json!({"reset": "yes"}), "reset"),
        ] {
            let e = s.execute("object_styles", &p).unwrap_err();
            assert!(e.contains(says), "{p}: {e}");
        }
        assert_eq!(*s.model, *before);
    }

    #[test]
    fn a_category_draws_its_object_styles_pens_cut_and_seen_in_plan_and_section_under_the_views_overrides() {
        let mut s = Session::new();
        s.script(
            r#"wall {"points": [[0,0],[8000,0],[8000,5000],[0,5000]], "closed": true}
               floor {}
               section {"start": [-1000, 2500], "end": [9000, 2500]}"#,
        )
        .unwrap();
        let (west, floor, section) = (100005, 100006, 100007);
        assert!(matches!(s.model.elements.get(floor), Some(crate::model::Element::Floor(_))));
        let plan = |s: &Session| {
            crate::render::draw(&s.model, 100000, View { angle: 0.0, scale: 0.1, cx: 4000.0, cy: 2500.0, width: 1000, height: 800 })
        };
        let cut = |s: &Session| {
            let view = crate::render::section_fit(&s.model, section, 800, 600);
            crate::render::section(&s.model, section, view)
        };
        // As a project starts: cut pen 10, the floor seen in pen 4.
        let d = plan(&s);
        assert!((widest(&d, west, Part::Cut) - d.width(Pen::CUT)).abs() < 1e-4);
        assert!((widest(&d, floor, Part::Projection) - d.width(Pen::PROJECTION)).abs() < 1e-4);
        // Walls cut in pen 13 and floors seen in pen 1: in plan, and in section where it cuts them.
        s.execute("object_styles", &json!({"categories": {"wall": {"cut": 13}, "floor": {"projection": 1}}})).unwrap();
        let d = plan(&s);
        assert!((widest(&d, west, Part::Cut) - d.width(Pen(13))).abs() < 1e-4, "{}", widest(&d, west, Part::Cut));
        assert!((widest(&d, floor, Part::Projection) - d.width(Pen(1))).abs() < 1e-4);
        let d = cut(&s);
        assert!((widest(&d, west, Part::Cut) - d.width(Pen(13))).abs() < 1e-4);
        // A wall's layers keep their own pen: the cut's weight is its outline's.
        assert!(d.pens.iter().all(|p| *p != Some(BY_CATEGORY)), "every mark replaced");
        // The view's Visibility/Graphics prevails.
        s.execute("graphics", &json!({"view": 100000, "categories": {"wall": {"cut": {"weight": 2}}}})).unwrap();
        let d = plan(&s);
        assert!((widest(&d, west, Part::Cut) - d.width(Pen(2))).abs() < 1e-4);
    }
}
