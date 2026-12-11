//! Manage > Fill Patterns > Edit Lines (egui's `fillpatterns.rs`, `families`): the lines of one fill pattern, a row for each family of parallel
//! lines with its angle, origin and spacing, a line added or taken away, and all of it sent as the pattern's `lines` (`fill_pattern`). A
//! family's dashes and its shift are kept as the pattern has them, so a dashed pattern's lines can be moved without making it whole. Above
//! the rows the pattern is drawn as the boxes have it, a drafting pattern at 5 points to its mm and a model one at a tenth of a point (a
//! drawn cell, `Cell::Canvas`); a pattern made of lines drawn in a plan is made in the plan.

use bimcraft_core::fills::{self, FillPattern, HatchLine, MAX_FAMILIES, Target};
use bimcraft_core::geom::P2;
use bimcraft_core::model::Model;
use rune::{LineCap, Shape, TextEdit};
use serde_json::json;

use super::{Cell, Choice, Discipline, Foot, Host, Outcome, Section, typed};
use crate::lang::{t, tf};
use crate::paint::rgb8;

/// The preview's size, points.
const PREVIEW: (f32, f32) = (260.0, 110.0);
/// The most strokes a preview draws: a pattern too dense for it is left blank rather than slow.
const MOST: usize = 4_000;

/// `p` drawn in a box of `size` points: a drafting pattern at 5 points to its mm, a model one at a tenth of a point; solid fills the box.
pub fn preview(p: &FillPattern, size: (f32, f32), dark: bool) -> Shape {
    let (paper, ink) = if dark { (rgb8(30, 32, 36), rgb8(225, 225, 225)) } else { (rgb8(255, 255, 255), rgb8(30, 30, 30)) };
    let (w, h) = size;
    let sheet = vec![[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]];
    if p.is_solid() {
        return Shape::new().fill(sheet, ink);
    }
    let mut shape = Shape::new().fill(sheet, paper);
    let px = if p.target == Target::Model { 0.1 } else { 5.0 };
    let (mw, mh) = (f64::from(w) / px, f64::from(h) / px);
    let ring = vec![P2(0.0, 0.0), P2(mw, 0.0), P2(mw, mh), P2(0.0, mh)];
    let strokes = fills::strokes(p, std::slice::from_ref(&ring), 1.0, (P2(0.0, 0.0), P2(mw, mh)), MOST).unwrap_or_default();
    let at = |q: P2| [(q.0 * px) as f32, h - (q.1 * px) as f32];
    for [a, b] in strokes {
        let (a, b) = (at(a), at(b));
        if !(a[0].is_finite() && a[1].is_finite() && b[0].is_finite() && b[1].is_finite()) {
            continue;
        }
        if (a[0] - b[0]).hypot(a[1] - b[1]) < 0.5 {
            // A dot: a small square.
            shape = shape
                .fill(vec![[a[0] - 0.7, a[1] - 0.7], [a[0] + 0.7, a[1] - 0.7], [a[0] + 0.7, a[1] + 0.7], [a[0] - 0.7, a[1] + 0.7]], ink);
        } else {
            shape = shape.line(a, b, 1.0, LineCap::Butt, ink);
        }
    }
    shape
}

/// The boxes of a line, in order: its angle, its origin's x and y, its spacing.
const WHAT: [&str; 4] = ["Angle", "X", "Y", "Spacing"];

pub struct PatternLines {
    /// The patterns the project has, and the one shown.
    names: Vec<String>,
    shown: usize,
    /// Its target, which says how long a new line's spacing is.
    target: Target,
    /// Its lines as they were read: a line's dashes and shift are kept from here.
    lines: Vec<HatchLine>,
    /// Four boxes for each line.
    edits: Vec<TextEdit>,
    said: Option<String>,
    error: Option<String>,
}

impl PatternLines {
    pub fn open(m: &Model) -> Result<PatternLines, String> {
        let names: Vec<String> = m.fill_patterns.keys().cloned().collect();
        let first = names.iter().position(|n| m.fill_patterns.get(n).is_some_and(|p| !p.lines.is_empty())).unwrap_or(0);
        if names.is_empty() {
            return Err(t("The project has no fill patterns.").to_string());
        }
        let mut d =
            PatternLines { names, shown: first, target: Target::default(), lines: Vec::new(), edits: Vec::new(), said: None, error: None };
        d.read(m);
        Ok(d)
    }

    /// The shown pattern's lines, as the project has them.
    fn read(&mut self, m: &Model) {
        let pattern = self.names.get(self.shown).and_then(|n| m.fill_patterns.get(n));
        self.target = pattern.map_or_else(Target::default, |p| p.target);
        self.lines = pattern.map(|p| p.lines.clone()).unwrap_or_default();
        self.edits = self.lines.iter().flat_map(Self::boxes).collect();
    }

    /// The four boxes of a line, as numbers are written in them.
    fn boxes(l: &HatchLine) -> [TextEdit; 4] {
        [l.angle, l.origin.0, l.origin.1, l.spacing].map(|x| TextEdit::new(format!("{}", (x * 1e6).round() / 1e6)))
    }

    /// The lines as typed: each one's numbers over what it was read as; or the first box that is no number.
    fn typed_lines(&self) -> Result<Vec<HatchLine>, String> {
        let pattern = self.names.get(self.shown).map_or("", String::as_str);
        let mut out = Vec::new();
        for (k, l) in self.lines.iter().enumerate() {
            let mut x = [0.0; 4];
            for (j, slot) in x.iter_mut().enumerate() {
                let text = self.edits.get(4 * k + j).map(typed).unwrap_or_default();
                *slot = match text.trim().replace(',', ".").parse::<f64>() {
                    Ok(v) if v.is_finite() => v,
                    _ => {
                        let what = tf("{} line {}: {}", &[pattern, &(k + 1).to_string(), t(WHAT[j])]);
                        return Err(format!("{what}: {}", tf("{} is not a number", &[text.trim()])));
                    }
                };
            }
            let mut line = l.clone();
            (line.angle, line.origin.0, line.origin.1, line.spacing) = (x[0], x[1], x[2], x[3]);
            out.push(line);
        }
        Ok(out)
    }
}

impl Discipline for PatternLines {
    fn title(&self) -> String {
        t("Fill Pattern Lines").to_string()
    }

    fn about(&self) -> String {
        t("Each line of a pattern: its angle, its origin and the spacing of its parallel lines. Dashes and shifts stay as the pattern has them.")
            .to_string()
    }

    fn width(&self) -> f32 {
        620.0
    }

    fn sections(&self) -> Vec<Section> {
        let pick = vec![Cell::text(t("Pattern"), 80.0), Cell::Pick { pick: 0, width: 300.0 }];
        let swatch = vec![Cell::canvas(0, PREVIEW.0, PREVIEW.1, t("Preview"), false)];
        let mut sections = vec![Section::new("", vec![pick, swatch])];
        if self.lines.is_empty() {
            sections.push(Section::new("", vec![vec![Cell::text(t("A solid fill has no lines."), 520.0)]]));
        } else {
            let mut rows = vec![vec![
                Cell::head("", 30.0),
                Cell::head(t(WHAT[0]), 90.0),
                Cell::head(t(WHAT[1]), 90.0),
                Cell::head(t(WHAT[2]), 90.0),
                Cell::head(t(WHAT[3]), 90.0),
            ]];
            let pattern = self.names.get(self.shown).map_or("", String::as_str);
            for k in 0..self.lines.len() {
                let n = (k + 1).to_string();
                let mut row = vec![Cell::text(n.clone(), 30.0)];
                for (j, what) in WHAT.iter().enumerate() {
                    row.push(Cell::field(4 * k + j, tf("{} line {}: {}", &[pattern, &n, t(what)]), "", 90.0));
                }
                row.push(Cell::button("delete", k, t("Delete"), true));
                rows.push(row);
            }
            sections.push(Section::new(tf("Lines of {}", &[pattern]), rows));
        }
        sections.push(Section::new("", vec![vec![Cell::button("add", 0, t("Add Line"), self.lines.len() < MAX_FAMILIES)]]));
        sections
    }

    /// The pattern as the boxes have it (the numbers typed, or what they were while one is no number).
    fn drawing(&self, id: usize, dark: bool) -> Option<Shape> {
        if id != 0 {
            return None;
        }
        let lines = self.typed_lines().unwrap_or_else(|_| self.lines.clone());
        Some(preview(&FillPattern { target: self.target, lines, drawn: None }, PREVIEW, dark))
    }

    fn stamp(&self, id: usize) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        let texts: Vec<&str> = self.edits.iter().map(|e| e.text.as_str()).collect();
        (id, self.lines.len(), self.target == Target::Model, texts).hash(&mut h);
        h.finish()
    }

    fn edit(&self, i: usize) -> Option<&TextEdit> {
        self.edits.get(i)
    }

    fn edit_mut(&mut self, i: usize) -> Option<&mut TextEdit> {
        self.edits.get_mut(i)
    }

    fn choice(&self, pick: usize) -> Option<Choice> {
        (pick == 0).then(|| Choice { name: t("Pattern").to_string(), options: self.names.clone(), current: Some(self.shown) })
    }

    fn choose(&mut self, pick: usize, option: usize, host: &mut dyn Host) {
        if pick == 0 && option < self.names.len() {
            self.shown = option;
            self.read(host.model());
            (self.said, self.error) = (None, None);
        }
    }

    fn press(&mut self, action: &str, arg: usize, host: &mut dyn Host) -> Outcome {
        (self.said, self.error) = (None, None);
        match action {
            "add" => {
                if self.lines.len() < MAX_FAMILIES {
                    // A model pattern's lines are metres apart on the building, a drafting one's millimetres on paper.
                    let line = HatchLine::simple(0.0, if self.target == Target::Model { 100.0 } else { 2.0 });
                    self.edits.extend(Self::boxes(&line));
                    self.lines.push(line);
                }
            }
            "delete" => {
                if arg < self.lines.len() {
                    self.lines.remove(arg);
                    // The four boxes of that line.
                    let mut at = 0;
                    self.edits.retain(|_| {
                        at += 1;
                        (at - 1) / 4 != arg
                    });
                }
            }
            "apply" => match (self.names.get(self.shown).cloned(), self.typed_lines()) {
                (_, Err(why)) => self.error = Some(why),
                (Some(name), Ok(lines)) => match host.execute("fill_pattern", &json!({"name": name, "lines": lines})) {
                    Ok(_) => {
                        self.read(host.model());
                        self.said = Some(t("Applied").to_string());
                    }
                    Err(why) => self.error = Some(crate::forms::cut(&why, 2_000)),
                },
                (None, Ok(_)) => {}
            },
            "close" => return Outcome::Close,
            _ => {}
        }
        Outcome::Keep
    }

    fn foot(&self) -> Vec<Foot> {
        vec![Foot::new("close", t("Close"), false), Foot::new("apply", t("Apply"), true)]
    }

    fn notes(&self) -> Vec<String> {
        self.said.iter().cloned().collect()
    }

    fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::App;
    use crate::discipline::Kind;

    /// The place of the box named `name` among the dialog's cells.
    fn box_named(d: &PatternLines, name: &str) -> Option<usize> {
        d.sections().into_iter().flat_map(|s| s.rows.into_iter().flatten()).find_map(|c| match c {
            Cell::Field { edit, name: n, .. } if n == name => Some(edit),
            _ => None,
        })
    }

    #[test]
    fn a_patterns_lines_are_typed_added_and_taken_away_and_its_dashes_and_shifts_are_kept() {
        let mut app = App::sample();
        let mut d = PatternLines::open(&app.session.model).expect("the project has patterns");
        let choice = d.choice(0).expect("the patterns");
        let hatch = choice
            .options
            .iter()
            .position(|n| app.session.model.fill_patterns.get(n).is_some_and(|p| p.whole_lines() && p.lines.len() == 1))
            .expect("a pattern of one whole line family");
        d.choose(0, hatch, &mut app);
        assert_eq!(d.lines.len(), 1);
        let name = d.names[hatch].clone();
        let at = box_named(&d, &tf("{} line {}: {}", &[&name, "1", "Angle"])).expect("a box for the angle");
        assert_eq!(at, 0);
        let was = app.session.model.fill_patterns.get(&name).map(|p| p.lines[0].angle).expect("the pattern");

        d.edit_mut(at).expect("the box").text = format!("{}", was + 5.0);
        d.press("apply", 0, &mut app);
        assert!(d.error().is_none(), "{:?}", d.error());
        assert_eq!(app.session.model.fill_patterns.get(&name).map(|p| p.lines[0].angle), Some(was + 5.0));
        assert_eq!(d.notes(), [t("Applied").to_string()]);

        d.press("add", 0, &mut app);
        assert_eq!((d.lines.len(), d.edits.len()), (2, 8), "a line is four boxes");
        d.press("apply", 0, &mut app);
        assert!(d.error().is_none(), "{:?}", d.error());
        assert_eq!(app.session.model.fill_patterns.get(&name).map(|p| p.lines.len()), Some(2));
        d.press("delete", 0, &mut app);
        assert_eq!((d.lines.len(), d.edits.len()), (1, 4));
        d.press("delete", 9, &mut app);
        assert_eq!(d.lines.len(), 1, "a line that is not there takes none away");
        d.press("apply", 0, &mut app);
        assert_eq!(app.session.model.fill_patterns.get(&name).map(|p| p.lines.len()), Some(1));

        d.edit_mut(at).expect("the box").text = "steep".to_string();
        d.press("apply", 0, &mut app);
        assert!(d.error().is_some_and(|e| e.contains("Angle")), "{:?}", d.error());
        d.edit_mut(at).expect("the box").text = "0".to_string();
        d.edit_mut(3).expect("the spacing").text = "0".to_string();
        d.press("apply", 0, &mut app);
        assert!(d.error().is_some(), "the core refuses lines closer than it allows");
    }

    #[test]
    fn a_solid_fill_has_no_lines_and_the_dialog_is_found_by_name() {
        let mut app = App::sample();
        let mut d = PatternLines::open(&app.session.model).expect("patterns");
        let solid = d.names.iter().position(|n| app.session.model.fill_patterns.get(n).is_some_and(|p| p.is_solid())).expect("Solid fill");
        d.choose(0, solid, &mut app);
        assert!(d.lines.is_empty() && d.edits.is_empty());
        assert!(
            d.sections().iter().any(|s| s
                .rows
                .iter()
                .flatten()
                .any(|c| matches!(c, Cell::Text { text, .. } if text == "A solid fill has no lines.")))
        );
        d.choose(0, 999, &mut app);
        assert!(
            crate::finder::find("fill pattern lines", &[]).iter().any(|h| h.found == crate::finder::Found::Discipline(Kind::PatternLines))
        );
        assert!(app.open_discipline(Kind::PatternLines));
    }

    #[test]
    fn the_pattern_is_drawn_as_the_boxes_have_it_and_what_cannot_be_drawn_is_left_blank() {
        let app = App::sample();
        let mut d = PatternLines::open(&app.session.model).expect("patterns");
        let hatch = d
            .names
            .iter()
            .position(|n| app.session.model.fill_patterns.get(n).is_some_and(|p| p.whole_lines() && p.lines.len() == 1))
            .expect("one family");
        let mut host = App::sample();
        d.choose(0, hatch, &mut host);
        assert!(d.sections().iter().any(|s| s.rows.iter().flatten().any(|c| matches!(c, Cell::Canvas { id: 0, live: false, .. }))));
        let was = d.stamp(0);
        let shape = d.drawing(0, false).expect("a preview");
        assert!(shape != Shape::new() && d.drawing(1, false).is_none());
        assert!(d.drawing(0, true) != Some(shape.clone()), "in a dark window the ink and the paper change places");
        // A line turned to another angle is a different drawing, and the picture is made again.
        let turned = d.lines[0].angle + 17.0;
        d.edit_mut(0).expect("the angle").text = format!("{turned}");
        assert_ne!(d.stamp(0), was);
        assert!(d.drawing(0, false) != Some(shape), "the boxes are what is drawn");
        d.edit_mut(0).expect("the angle").text = "steep".to_string();
        assert!(d.drawing(0, false).is_some(), "a box that is no number draws what the pattern was");

        let solid = FillPattern::default();
        assert!(solid.is_solid() && preview(&solid, PREVIEW, false) != preview(&solid, PREVIEW, true), "a solid fill is the box filled");
        let thin = FillPattern { target: Target::Drafting, lines: vec![HatchLine::simple(0.0, 0.05)], drawn: None };
        assert!(preview(&thin, PREVIEW, false) != Shape::new(), "too dense to draw is paper, not a hang");
    }
}
