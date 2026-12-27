//! Lengths while a form or a profile is sketched in the Family Editor: the numbers of the shape being drawn beside the pointer,
//! typed as in the project's views (Tab to the other, Enter or a click to place the point), and the length of a line picked,
//! typed on the Options Bar.

use super::sketch::FormSketch;
use super::*;
use bimcraft_core::curves::Curve;
use bimcraft_core::draw::{self as shapes, Shape};
use bimcraft_core::geom::P2;
use bimcraft_core::snap;
use bimcraft_core::units::Units;

/// Points this near, mm, are one.
const NEAR: f64 = 0.01;

/// What a line's two numbers are.
const LINE: [&str; 2] = ["Length", "Angle"];

/// The numbers typed for the point to come, the one the digits go to, and where the pointer was last.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Typed {
    pub(crate) texts: [String; 2],
    pub(crate) field: usize,
    aim: Option<P2>,
    /// The ends the picked line's Length would move, for their arrows, or why it can't change; and the sketch it was worked out
    /// for ([`FamilyEditor::length_key`]).
    answer: Option<(u64, Result<Ends, String>)>,
}

impl FormSketch {
    /// The numbers the shape being drawn takes for its next point; none when no point is begun.
    fn numbers(&self) -> &'static [&'static str] {
        let (Some(shape), false) = (self.tool, self.points.is_empty()) else { return &[] };
        if self.edit.is_some() || self.pasting.is_some() || matches!(shape, Shape::Fillet | Shape::PickLines) {
            return &[];
        }
        match shapes::numbers(shape, self.points.len()) {
            [] => &LINE,
            names => names,
        }
    }

    /// What number `i` typed comes to: mm, or degrees.
    fn number(&self, i: usize, units: Units) -> Option<f64> {
        let text = self.typing.texts.get(i)?.trim();
        if text.is_empty() {
            return None;
        }
        let v = if self.numbers().get(i) == Some(&"Angle") { crate::canvas::parse_angle(text) } else { units.parse(text) };
        v.filter(|v| v.is_finite() && v.abs() <= bimcraft_core::model::MAX_COORD)
    }

    /// The next point with the pointer at `cursor`: where the numbers typed put it, the pointer's own for what isn't typed.
    pub(super) fn typed_point(&mut self, cursor: P2, units: Units) -> P2 {
        self.typing.aim = Some(cursor);
        self.point_at(cursor, units)
    }

    fn point_at(&self, cursor: P2, units: Units) -> P2 {
        let names = self.numbers();
        let typed: Vec<Option<f64>> = (0..names.len()).map(|i| self.number(i, units)).collect();
        if typed.iter().all(Option::is_none) {
            return cursor;
        }
        if names != LINE {
            let shape = self.tool.unwrap_or(Shape::Line);
            return shapes::typed(shape, &self.points, cursor, &typed).unwrap_or(cursor);
        }
        let Some(&from) = self.points.last() else { return cursor };
        let toward = match typed[1] {
            Some(deg) => P2(deg.to_radians().cos(), deg.to_radians().sin()),
            None if cursor.dist(from) > NEAR => (cursor - from).unit(),
            None => P2(1.0, 0.0),
        };
        from + toward * typed[0].unwrap_or_else(|| (cursor - from).dot(toward).abs())
    }

    /// The keys that type the numbers, taken before a shortcut or a tool reads them; on Enter the point is placed. What is
    /// wrong with what is typed, if it doesn't read.
    pub(super) fn type_numbers(&mut self, ctx: &Context, units: Units) -> Option<String> {
        let names = self.numbers();
        if names.is_empty() {
            self.typing = Typed { answer: self.typing.answer.take(), ..Typed::default() };
            return None;
        }
        let field = self.typing.field.min(names.len() - 1);
        let begun = self.typing.texts.iter().any(|t| !t.is_empty());
        let (mut tab, mut enter, mut back, mut escape) = (false, false, false, false);
        let mut text = String::new();
        ctx.input_mut(|i| {
            i.events.retain(|e| match e {
                egui::Event::Text(s) => {
                    let started = begun || !text.is_empty();
                    let number =
                        s.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | '-' | '\'' | '"') || started && matches!(c, ' ' | '/'));
                    if number {
                        text.push_str(s);
                    }
                    !number
                }
                egui::Event::Key { key, pressed: true, modifiers, .. } if modifiers.is_none() => {
                    match key {
                        egui::Key::Tab => tab = true,
                        egui::Key::Enter if begun => enter = true,
                        egui::Key::Backspace if begun => back = true,
                        egui::Key::Escape if begun => escape = true,
                        // Its text is what is typed.
                        egui::Key::Space if begun => {}
                        _ => return true,
                    }
                    false
                }
                _ => true,
            });
        });
        if tab || begun || !text.is_empty() {
            // Tab is the numbers' and no step to the window's next button, which a space typed after it would press; nor has a
            // button that had the keyboard before it any claim on what is typed.
            ctx.memory_mut(|m| {
                m.move_focus(egui::FocusDirection::None);
                if let Some(f) = m.focused() {
                    m.surrender_focus(f);
                }
            });
        }
        if escape {
            self.typing.texts = Default::default();
            return None;
        }
        let room = 32usize.saturating_sub(self.typing.texts[field].len());
        self.typing.texts[field].extend(text.chars().take(room));
        if back {
            self.typing.texts[field].pop();
        }
        self.typing.field = if tab { (field + 1) % names.len() } else { field };
        if !enter {
            return None;
        }
        for (i, name) in names.iter().enumerate() {
            let typed = self.typing.texts[i].trim();
            if !typed.is_empty() && self.number(i, units).is_none_or(|v| v <= 0.0 && *name != "Angle") {
                return Some(match *name {
                    "Angle" => tf("`{}` is not an angle", &[typed]),
                    _ => tf("`{}` is not a length", &[typed]),
                });
            }
        }
        let aim = self.typing.aim.or(self.points.last().copied())?;
        let p = self.point_at(aim, units);
        let said = self.click(p, 0.0, false, &|| Err(String::new()));
        self.typing.texts = Default::default();
        self.typing.field = 0;
        said
    }

    /// Whether digits, Tab and Enter are the numbers' now.
    pub(super) fn types_numbers(&self) -> bool {
        !self.numbers().is_empty()
    }

    /// The point clicked spends what was typed for it.
    pub(super) fn numbers_spent(&mut self) {
        self.typing.texts = Default::default();
        self.typing.field = 0;
    }

    /// The numbers as they read with the next point at `next`, the one the digits go to in brackets once one is typed.
    pub(crate) fn reading(&self, next: P2, units: Units) -> Option<String> {
        let names = self.numbers();
        let &from = self.points.last()?;
        let now = match names {
            [] => return None,
            n if *n == LINE => vec![from.dist(next), snap::ruler(from, next).angle],
            _ => shapes::reading(self.tool?, &self.points, next),
        };
        let begun = self.typing.texts.iter().any(|t| !t.is_empty());
        let said = names.iter().zip(now).enumerate().map(|(i, (name, v))| {
            let text = self.typing.texts[i].trim();
            let shown = match *name {
                _ if !text.is_empty() => text.to_string(),
                "Angle" => format!("{}°", (v * 100.0).round() / 100.0 + 0.0),
                "Radius" => format!("R {}", units.with_unit(v)),
                _ => units.with_unit(v),
            };
            if begun && i == self.typing.field { format!("[{shown}]") } else { shown }
        });
        let said: Vec<String> = said.collect();
        Some(said.join(if names == ["Width", "Height"] { " × " } else { "  " }))
    }

    /// The one straight line picked with Modify, and its length.
    pub(crate) fn picked_length(&self) -> Option<(usize, f64)> {
        let mut picked = self.sketch.picked.iter();
        let (Some(&i), None) = (picked.next(), picked.next()) else { return None };
        if self.tool.is_some() || self.edit.is_some() {
            return None;
        }
        let c = &self.sketch.lines.get(i)?.curve;
        (c.kind() == "line").then(|| (i, c.start().dist(c.end())))
    }
}

/// Which ends of a line a new length moves.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Ends {
    Start,
    End,
    Both,
}

/// `curves` with the straight line `i` made `length` long by moving `ends` of it. What joins a moved end goes along whole up to
/// the first line that can take the change up in its own length, one running back beside the picked line; where the shape comes
/// round to the held end without one, a sloping line takes it, so what is square stays square.
fn lengthened(curves: &[Curve], i: usize, length: f64, ends: Ends) -> Option<Vec<Curve>> {
    let (a, b) = curves.get(i).map(|c| (c.start(), c.end()))?;
    let by = length - a.dist(b);
    let out = match ends {
        Ends::End => stretched(curves, i, (a, b), by),
        Ends::Start => stretched(curves, i, (b, a), by),
        Ends::Both => {
            let half = stretched(curves, i, (a, b), by / 2.0);
            let b = half[i].end();
            stretched(&half, i, (b, a), by / 2.0)
        }
    };
    // None left without a length.
    let whole = |(old, new): (&Curve, &Curve)| old.length() <= NEAR || new.length() > NEAR;
    curves.iter().zip(&out).all(whole).then_some(out)
}

/// `curves` with line `i`'s end `going` moved `by` away from its end `held`.
fn stretched(curves: &[Curve], i: usize, (held, going): (P2, P2), by: f64) -> Vec<Curve> {
    let along = (going - held).unit();
    let shift = along * by;
    let straight = |c: &Curve| c.kind() == "line";
    // The points that go when the lines of `taking` move at one end only.
    let reach = |taking: &[usize]| {
        let (mut points, mut met, mut at) = (vec![going], vec![i], 0);
        while let Some(p) = points.get(at).copied() {
            at += 1;
            for (j, c) in curves.iter().enumerate() {
                let (a, b) = (c.start(), c.end());
                let other = if a.dist(p) <= NEAR {
                    b
                } else if b.dist(p) <= NEAR {
                    a
                } else {
                    continue;
                };
                if met.contains(&j) {
                    continue;
                }
                met.push(j);
                let run = other - p;
                let back = straight(c) && run.unit().cross(along).abs() < 1e-6 && run.dot(along) < 0.0 && a.dist(b) + by > NEAR;
                if !back && !taking.contains(&j) && !points.iter().any(|q| q.dist(other) <= NEAR) {
                    points.push(other);
                }
            }
        }
        (points, met)
    };
    let returns = |points: &[P2]| points.iter().any(|p| p.dist(held) <= NEAR);
    let sloping = |c: &Curve| {
        let d = (c.end() - c.start()).unit();
        !straight(c) || (d.cross(along).abs() > 1e-6 && d.dot(along).abs() > 1e-6)
    };
    let mut taking = Vec::new();
    let mut points = loop {
        let (points, met) = reach(&taking);
        if !returns(&points) {
            break points;
        }
        match met.into_iter().find(|j| *j != i && !taking.contains(j) && sloping(&curves[*j])) {
            Some(j) => taking.push(j),
            None => break vec![going],
        }
    };
    points.retain(|p| p.dist(held) > NEAR);
    let goes = |p: P2| points.iter().any(|q| q.dist(p) <= NEAR);
    // Each line's new ends from its old ones, set once.
    let set = |(j, c): (usize, &Curve)| {
        let (a, b) = (c.start(), c.end());
        match (goes(a), goes(b)) {
            (false, false) => c.clone(),
            (true, true) if j != i => c.map(|p| p + shift),
            (at_a, at_b) if straight(c) => Curve::line(if at_a { a + shift } else { a }, if at_b { b + shift } else { b }),
            (true, _) => c.moved(a, a + shift),
            (_, _) => c.moved(b, b + shift),
        }
    };
    curves.iter().enumerate().map(set).collect()
}

impl FormSketch {
    /// The ends of line `i` a new length may move, the best first: the one farther from the family's origin, so the shape stays
    /// on it, or both by half where they are as far, so a centred shape stays centred.
    fn ends_to_move(&self, i: usize) -> Vec<Ends> {
        let Some(l) = self.sketch.lines.get(i) else { return Vec::new() };
        let origin = P2(0.0, 0.0);
        let (a, b) = (l.start().dist(origin), l.end().dist(origin));
        if (a - b).abs() <= NEAR {
            vec![Ends::Both, Ends::End, Ends::Start]
        } else if a < b {
            vec![Ends::End, Ends::Start, Ends::Both]
        } else {
            vec![Ends::Start, Ends::End, Ends::Both]
        }
    }

    fn curves(&self) -> Vec<Curve> {
        self.sketch.lines.iter().map(|l| l.curve.clone()).collect()
    }

    fn set_curves(&mut self, curves: Vec<Curve>) {
        for (l, c) in self.sketch.lines.iter_mut().zip(curves) {
            l.curve = c;
        }
    }

    /// Where the picked line's length moves it, and which way, for the arrows at its ends.
    pub(crate) fn length_arrows(&self) -> Vec<(P2, P2)> {
        let (Some((i, _)), Some((_, Ok(ends)))) = (self.picked_length(), &self.typing.answer) else { return Vec::new() };
        let Some(l) = self.sketch.lines.get(i) else { return Vec::new() };
        let (a, b) = (l.start(), l.end());
        let out = (b - a).unit();
        let mut arrows = Vec::new();
        if *ends != Ends::Start {
            arrows.push((b, out));
        }
        if *ends != Ends::End {
            arrows.push((a, out * -1.0));
        }
        arrows
    }
}

impl FamilyEditor {
    /// The sketch's lines with line `i` made `length` long, and the ends that moved: the best way ([`FormSketch::ends_to_move`])
    /// that the sketch's labels, locks and EQ leave alone. None where they hold the line at another length.
    fn length_way(&mut self, i: usize, length: f64) -> Result<(Ends, Vec<Curve>), String> {
        let Some(s) = self.sketch.as_ref() else { return Err(String::new()) };
        let (was, ways) = (s.curves(), s.ends_to_move(i));
        let holding = self.sketch_dimensions().iter().any(|d| d.label.is_some() || !d.locked.is_empty() || d.equal || d.alignment);
        let mut fits = false;
        for ends in ways {
            let Some(curves) = lengthened(&was, i, length, ends) else { continue };
            fits = true;
            let free = !holding || {
                if let Some(s) = self.sketch.as_mut() {
                    s.set_curves(curves.clone());
                }
                let free = self.sketch_stands().unwrap_or(false);
                if let Some(s) = self.sketch.as_mut() {
                    s.set_curves(was.clone());
                }
                free
            };
            if free {
                return Ok((ends, curves));
            }
        }
        Err(if let Err(why) = self.sketch_stands() {
            // The sketch doesn't solve as it is: no length of this line's is to blame.
            why
        } else if fits {
            t("A dimension or a lock sets this length: unlock it, or change its parameter in Family Types.").to_string()
        } else {
            t("At that length a line next to this one would have none left.").to_string()
        })
    }

    /// What the answer for line `i` hangs on: the family with the sketch as it is, the type previewed and the line.
    fn length_key(&self, i: usize) -> u64 {
        let mut h = DefaultHasher::new();
        i.hash(&mut h);
        match self.sketch_family() {
            Ok(f) => serde_json::to_string(&f).unwrap_or_default().hash(&mut h),
            Err(e) => (e, format!("{:?}", self.sketch.as_ref().map(|s| s.curves()))).hash(&mut h),
        }
        (self.picked, serde_json::to_string(&self.preview_params).unwrap_or_default()).hash(&mut h);
        h.finish()
    }

    /// Which ends a new length of the picked line `i`, `now` long, would move, or why it has none: worked out again only when
    /// the sketch has changed, since each try solves the family.
    fn length_answer(&mut self, i: usize, now: f64) -> Result<Ends, String> {
        let key = self.length_key(i);
        if let Some((_, known)) = self.sketch.as_ref().and_then(|s| s.typing.answer.as_ref()).filter(|(k, _)| *k == key) {
            return known.clone();
        }
        let answer = self.length_way(i, now + 1.0).map(|(ends, _)| ends);
        if let Some(s) = self.sketch.as_mut() {
            s.typing.answer = Some((key, answer.clone()));
        }
        answer
    }

    /// The picked line `i` made `length` long.
    pub(crate) fn set_length(&mut self, i: usize, length: f64) -> Result<(), String> {
        if !(length.is_finite() && length > NEAR && length <= bimcraft_core::model::MAX_COORD) {
            return Err(t("A line's length has to be over 0.").to_string());
        }
        let (_, curves) = self.length_way(i, length)?;
        if let Some(s) = self.sketch.as_mut() {
            s.set_curves(curves);
            let picked = std::mem::take(&mut s.sketch.picked);
            s.sketch.changed();
            s.sketch.picked = picked;
        }
        Ok(())
    }
}

/// The Options Bar's Length of the one line picked while sketching: typed, the line takes it on Enter or when it is left;
/// greyed where a dimension's label or a lock sets it.
pub(super) fn length_bar(ui: &mut Ui, ed: &mut FamilyEditor) -> Option<String> {
    let Some((i, now)) = ed.sketch.as_ref().and_then(|s| s.picked_length()) else {
        if let Some(s) = ed.sketch.as_mut() {
            s.typing.answer = None;
        }
        return None;
    };
    let way = ed.length_answer(i, now);
    ui.separator();
    let l = ui.label(t("Length"));
    let mut length = now;
    let size = [90.0, ui.spacing().interact_size.y];
    let field =
        |ui: &mut Ui| ui.add_sized(size, crate::length::model(&mut length, 0.0..=bimcraft_core::model::MAX_COORD)).labelled_by(l.id);
    let r = ui.add_enabled_ui(way.is_ok(), field).inner;
    if let Err(why) = way {
        r.on_disabled_hover_text(why);
        return None;
    }
    if (length - now).abs() > 1e-9 { ed.set_length(i, length).err() } else { None }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn outline(points: &[(f64, f64)]) -> Vec<Curve> {
        let at = |i: usize| P2(points[i % points.len()].0, points[i % points.len()].1);
        (0..points.len()).map(|i| Curve::line(at(i), at(i + 1))).collect()
    }

    /// Outline `points`, its line 0 made `length` long by moving `ends`.
    fn made(points: &[(f64, f64)], length: f64, ends: Ends) -> Vec<(f64, f64)> {
        let out = lengthened(&outline(points), 0, length, ends).expect("a way");
        for (i, c) in out.iter().enumerate() {
            assert!(c.end().dist(out[(i + 1) % out.len()].start()) < 1e-9, "closed: {out:?}");
        }
        out.iter().map(|c| (c.start().0.round(), c.start().1.round())).collect()
    }

    #[test]
    fn a_neighbour_in_line_keeps_its_length() {
        let two = [(0.0, 0.0), (600.0, 0.0), (1200.0, 0.0), (1200.0, 400.0), (0.0, 400.0)];
        assert_eq!(made(&two, 1200.0, Ends::End), [(0.0, 0.0), (1200.0, 0.0), (1800.0, 0.0), (1800.0, 400.0), (0.0, 400.0)]);
        assert_eq!(made(&two, 300.0, Ends::End), [(0.0, 0.0), (300.0, 0.0), (900.0, 0.0), (900.0, 400.0), (0.0, 400.0)]);
    }

    #[test]
    fn a_centred_shape_grows_both_ways() {
        let slab = [(-300.0, -200.0), (300.0, -200.0), (300.0, 200.0), (-300.0, 200.0)];
        assert_eq!(made(&slab, 900.0, Ends::Both), [(-450.0, -200.0), (450.0, -200.0), (450.0, 200.0), (-450.0, 200.0)]);
    }

    #[test]
    fn upright_sides_stay_upright() {
        // A right triangle: the sloping side takes it, whichever end has it.
        assert_eq!(made(&[(0.0, 0.0), (600.0, 0.0), (0.0, 200.0)], 900.0, Ends::End), [(0.0, 0.0), (900.0, 0.0), (0.0, 200.0)]);
        assert_eq!(made(&[(0.0, 0.0), (600.0, 0.0), (600.0, 200.0)], 900.0, Ends::End), [(0.0, 0.0), (900.0, 0.0), (900.0, 200.0)]);
        // A chamfered board: the chamfer keeps its shape and the top takes it.
        let board = [(0.0, 0.0), (80.0, 0.0), (100.0, 20.0), (100.0, 50.0), (0.0, 50.0)];
        assert_eq!(made(&board, 130.0, Ends::End), [(0.0, 0.0), (130.0, 0.0), (150.0, 20.0), (150.0, 50.0), (0.0, 50.0)]);
    }

    #[test]
    fn no_line_is_left_without_a_length() {
        for (length, ends) in [(200.0, Ends::End), (100.0, Ends::Both), (1.0, Ends::Start)] {
            let l = [(0.0, 0.0), (600.0, 0.0), (600.0, 300.0), (400.0, 300.0), (400.0, 100.0), (0.0, 100.0)];
            if let Some(out) = lengthened(&outline(&l), 0, length, ends) {
                assert!(out.iter().all(|c| c.length() > NEAR), "{out:?}");
            }
        }
    }
}
