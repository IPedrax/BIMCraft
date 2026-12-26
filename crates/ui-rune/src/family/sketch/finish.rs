//! Starting a sketch, and ending it (egui's `create_form`, `edit_form_sketch`, `finish_form_sketch`, `finish_f6`, `sketched_form`,
//! `commit_form`): Create > Extrusion, Blend, Revolve, Sweep or Swept Blend (solid or void), Edit Extrusion and the others on a form
//! drawn again, Finish Edit Mode, which checks the lines as the core checks a sketch and puts the form in the draft as one `family`
//! command (a step of its history; refused, the draft stays as it was and sketch mode stays open), and Cancel Edit Mode, which leaves
//! the draft as it was.

use std::collections::BTreeMap;

use bimcraft_core::family::forms::{FormKind, Swept};
use bimcraft_core::family::sketch::{self as fs, Finish, FormLine};
use bimcraft_core::family::{Expr, Family, FamilyDimension, Form, PlaneRef, Val};
use bimcraft_core::ids::Guid;
use bimcraft_core::sketch::{Problem, SketchLine};
use bimcraft_core::units::Units;
use serde_json::json;

use super::form::{AXIS, FormSketch, Part, expr_text, is_axis, text_expr};
use crate::family::FamilyDoc;
use crate::family::scene::worth;
use crate::family::select::{How, Picked};
use crate::lang::{t, tf};

/// What a line is called to whoever draws it: by its id once it has one, else new.
fn name(l: &SketchLine, i: usize) -> String {
    if l.id != 0 { tf("Line {}", &[&l.id.to_string()]) } else { tf("New line {}", &[&(i + 1).to_string()]) }
}

/// What is wrong with the lines, said for whoever drew them (egui's `friendly`): what to fix, kind by kind, the first places it is, in the
/// project's units, and the lines by name.
pub fn friendly(problems: &[Problem], lines: &[SketchLine], units: Units) -> String {
    let named = |ls: &[usize]| {
        let names: Vec<String> = ls.iter().filter_map(|&i| lines.get(i).map(|l| name(l, i))).collect();
        names.join(", ")
    };
    let place = |p: &Problem| match p.at() {
        Some(q) => tf("{} at x {}, y {}", &[&named(&p.lines()), &units.with_unit(q.0), &units.with_unit(q.1)]),
        None => named(&p.lines()),
    };
    let mut out: Vec<String> = Vec::new();
    let mut kinds: Vec<u8> = problems.iter().map(Problem::rank).collect();
    kinds.dedup();
    for rank in kinds {
        let these: Vec<&Problem> = problems.iter().filter(|p| p.rank() == rank).collect();
        let Some(first) = these.first() else { continue };
        let n = these.len().to_string();
        let headline = match first {
            Problem::Empty => t("There are no lines yet: draw the outline.").to_string(),
            Problem::TooMany { .. } => t("The sketch has too many lines.").to_string(),
            Problem::OutOfRange { .. } => t("A line has a point too far out to draw.").to_string(),
            Problem::TooShort { .. } => t("A line is too short: its ends are 1 mm apart or less.").to_string(),
            Problem::Malformed { .. } => t("A line isn't one that can be drawn: two of its points lie on each other.").to_string(),
            Problem::Cross { .. } => tf("Lines intersect ({}): a loop can't cross itself or another loop.", &[&n]),
            Problem::Overlap { .. } => tf("Lines overlap ({}): one lies along another, or a line is drawn twice.", &[&n]),
            Problem::Branch { .. } => tf("Three or more lines meet at a point ({}): a loop passes each point once.", &[&n]),
            Problem::Open { .. } => tf("The loop is open: {} line ends don't meet another line.", &[&n]),
            Problem::NoArea { .. } => t("A loop encloses no area.").to_string(),
            Problem::Separate { count } => {
                tf("Draw one outline, with any openings inside it: these lines make {} separate outlines.", &[&count.to_string()])
            }
        };
        out.push(headline);
        let places: Vec<String> = these.iter().take(3).map(|p| place(p)).filter(|s| !s.is_empty()).collect();
        if !places.is_empty() {
            let more = these.len().saturating_sub(places.len());
            let mut line = places.join("; ");
            if more > 0 {
                line = tf("{}; and {} more", &[&line, &more.to_string()]);
            }
            out.push(format!("  {line}"));
        }
    }
    if problems.iter().any(|p| !p.lines().is_empty()) {
        out.push(t("The lines are shown in red.").to_string());
    }
    out.join("\n")
}

impl FormSketch {
    /// The Finish checks (`finish_check`): every line gets a GUID of its own, so a dimension can name it; then what is drawn must make
    /// loops (a Blend's base and top, a sweep's path as one chain and its profiles closed, a revolve's profile on one side of its axis).
    /// Refused, saying what to fix, the lines it is about in `lines.wrong` and the part they are in put on screen.
    /// `of_family` where it redraws a Sweep of a profile family, whose profile isn't drawn here: none needed.
    pub fn check(&mut self, units: Units, of_family: bool) -> Result<(), String> {
        for l in self.lines.lines.iter_mut().chain(self.parts.iter_mut().flatten()).filter(|l| l.guid.is_nil()) {
            l.guid = Guid::new();
        }
        if !matches!(self.kind, FormKind::Extrusion | FormKind::Revolve) {
            return self.check_parts(units, of_family);
        }
        let boundary = self.boundary();
        if let Err(why) = fs::finish_check(&boundary, self.axis(), self.kind == FormKind::Revolve) {
            let text = match why {
                Finish::Problems(problems) => {
                    // The lines it is about, by their places among all the sketch's lines.
                    let all: Vec<usize> =
                        (0..self.lines.lines.len()).filter(|i| self.lines.lines.get(*i).is_some_and(|l| !is_axis(l))).collect();
                    self.lines.wrong = problems.iter().flat_map(Problem::lines).filter_map(|i| all.get(i).copied()).collect();
                    friendly(&problems, &boundary, units)
                }
                Finish::NoAxis => t("A revolve needs an axis line: draw one with Axis Line.").to_string(),
                Finish::CrossesAxis => t("The profile crosses the axis line: draw it to one side of the axis.").to_string(),
            };
            return Err(text);
        }
        Ok(())
    }

    fn check_parts(&mut self, units: Units, of_family: bool) -> Result<(), String> {
        let kind = self.kind;
        let parts: &[Part] = match kind {
            FormKind::Blend => &[Part::Main, Part::Top],
            FormKind::Sweep if of_family && self.part_lines(Part::Profile).is_empty() => &[Part::Main],
            FormKind::Sweep => &[Part::Main, Part::Profile],
            _ => &[Part::Main, Part::Profile, Part::End],
        };
        for &p in parts {
            let lines: Vec<SketchLine> = self.part_lines(p).to_vec();
            if p == Part::Main && kind.swept() {
                let problem = match self.path() {
                    Ok(p) if p.closed && kind == FormKind::SweptBlend => Some(
                        t("it closes, and a swept blend needs two ends, one for each profile: leave a line or an edge out.").to_string(),
                    ),
                    Ok(_) => None,
                    Err(e) => Some(e),
                };
                if let Some(e) = problem {
                    self.set_part(Part::Main);
                    return Err(tf("The path can't be swept along: {}", &[&e]));
                }
                continue;
            }
            if let Err(Finish::Problems(problems)) = fs::finish_check(&lines, None, false) {
                self.set_part(p);
                self.lines.wrong = problems.iter().flat_map(Problem::lines).collect();
                let which = match p {
                    Part::Main => t("The base"),
                    Part::Top => t("The top"),
                    Part::Profile if kind == FormKind::SweptBlend => t("Profile 1"),
                    Part::Profile => t("The profile"),
                    Part::End => t("Profile 2"),
                };
                return Err(format!("{which}: {}", friendly(&problems, &lines, units)));
            }
        }
        Ok(())
    }

    /// The form the sketch makes as it is now, unchecked (what Finish puts in the draft once the lines pass its checks), over `before`,
    /// the form it was (a default one for a new form). A line kept from the form keeps its id, its GUID and, where it came back to
    /// where it was shown, its formulas.
    pub fn sketched_form(&self, before: &Form, values: &BTreeMap<String, Val>) -> Form {
        let mut num = |e: &Expr| worth(e, values).ok_or_else(|| tf("{} can't be worked out", &[&expr_text(e)]));
        let material = self.material.trim().to_string();
        let mut form = if matches!(self.kind, FormKind::Extrusion | FormKind::Revolve) {
            let mut lines = fs::lines_of(&self.boundary());
            if self.kind == FormKind::Revolve
                && let Some([a, b]) = self.axis()
            {
                let n = |x: f64| Expr::Number(x);
                // The sketch's axis line's GUID, which its dimensions name; the form's where it has none.
                let was = before.axis_line();
                let axis_guid = self.lines.lines.iter().find(|l| is_axis(l)).map(|l| l.guid).filter(|g| !g.is_nil());
                let guid = axis_guid.or(was.map(|l| l.guid)).unwrap_or_default();
                lines.push(FormLine {
                    id: was.filter(|l| l.guid == guid).map_or(0, |l| l.id),
                    guid,
                    axis: true,
                    ..FormLine::line([n(a.0), n(a.1)], [n(b.0), n(b.1)])
                });
            }
            let lines = fs::kept(&before.sketch, &self.shown[0], lines, &mut num);
            let mut form =
                Form { host: self.host, from: text_expr(&self.from), to: text_expr(&self.to), void: self.void, material, ..before.clone() };
            form.sketch = lines;
            form
        } else {
            let kind = self.kind;
            let drawn: Vec<Vec<FormLine>> = Part::ALL.iter().map(|p| fs::lines_of(self.part_lines(*p))).collect();
            let none = Swept::default();
            let was = before.sweep.as_ref().unwrap_or(&none);
            let mut keep = |old: &[FormLine], k: usize| fs::kept(old, &self.shown[k], drawn[k].clone(), &mut num);
            // A path of legs and the profile families aren't drawn here: they are kept as they were.
            let sketch = if was.path.is_empty() { keep(&before.sketch, 0) } else { Vec::new() };
            let top = if kind == FormKind::Blend { keep(&before.top, 1) } else { Vec::new() };
            let sweep = kind.swept().then(|| Swept {
                profile: if was.family.is_some() { Vec::new() } else { keep(&was.profile, 2) },
                end: if kind == FormKind::SweptBlend && was.end_family.is_none() { keep(&was.end, 3) } else { Vec::new() },
                family: was.family.clone(),
                end_family: if kind == FormKind::SweptBlend { was.end_family.clone() } else { None },
                path: was.path.clone(),
                on_face: was.on_face.clone(),
            });
            let (from, to) =
                if kind == FormKind::Blend { (text_expr(&self.from), text_expr(&self.to)) } else { (Expr::Number(0.0), Expr::Number(0.0)) };
            Form {
                host: self.host,
                from,
                to,
                void: self.void,
                material,
                sketch,
                top,
                sweep,
                twist: if matches!(kind, FormKind::Blend | FormKind::SweptBlend) { self.twist } else { 0 },
                ..before.clone()
            }
        };
        if form.guid.is_nil() {
            form.guid = self.guid;
        }
        form
    }
}

impl FamilyDoc {
    /// Whether a form is being sketched.
    pub fn sketching(&self) -> bool {
        self.sketch.form.is_some()
    }

    /// The values of the type previewed, which the numbers and formulas of the sketch are read with; none where the family has none.
    pub fn sketch_values(&self) -> BTreeMap<String, Val> {
        self.family().and_then(|f| f.values(&self.preview_type(), &BTreeMap::new()).ok()).unwrap_or_default()
    }

    /// Create > Extrusion, Blend, Revolve, Sweep or Swept Blend, solid or `void`: sketch mode on `host`. The selection is let go.
    pub fn start_sketch(&mut self, kind: FormKind, void: bool, host: PlaneRef) -> Result<(), String> {
        let family = self.family().ok_or_else(|| t("There is no family.").to_string())?;
        if family.adaptive.is_some() {
            return Err(t("An adaptive family is made of points: it has no forms to sketch.").to_string());
        }
        family.frame(&host)?;
        let mut s = FormSketch::new(None, kind, void, host, Vec::new(), Guid::new(), self.sketch.chain);
        s.sync_depth();
        s.track();
        self.sketch.form = Some(s);
        self.selection.clear();
        // Every tool of slices 6 and 7 is put down: the canvas is the sketch's now.
        self.tool_down();
        self.dims.drop_tools();
        Ok(())
    }

    /// Edit Extrusion, Edit Revolve, Edit Blend, Edit Sweep or Edit Swept Blend on form `i`: its lines worked out for the type
    /// previewed, each keeping its id and GUID, sketched again where they are.
    pub fn edit_sketch(&mut self, i: usize) -> Result<(), String> {
        let family = self.family().ok_or_else(|| t("There is no family.").to_string())?;
        let f = family.forms.get(i).ok_or_else(|| t("the form is gone").to_string())?.clone();
        if !f.mesh.is_empty() {
            return Err(t("A mesh from a file has no sketch to edit.").to_string());
        }
        if !f.code.is_empty() {
            return Err(tf("{} stands where its code puts it: change its code to change it.", &[t("Model by Code")]));
        }
        family.frame(&f.host)?;
        let values = self.sketch_values();
        // As the type previewed flexes it: where its locks and labels put its lines.
        let flexed = family.flexed(&values).ok().and_then(|x| x.forms.get(i).cloned()).unwrap_or_else(|| f.clone());
        let none = Swept::default();
        let sweep = flexed.sweep.as_ref().unwrap_or(&none);
        let shown = [flexed.sketch.clone(), flexed.top.clone(), sweep.profile.clone(), sweep.end.clone()];
        let mut num = |e: &Expr| worth(e, &values).ok_or_else(|| tf("{} can't be worked out", &[&expr_text(e)]));
        let mut parts: [Vec<SketchLine>; 4] = Default::default();
        for (k, group) in shown.iter().enumerate() {
            for l in group {
                let mut drawn = l.curve(&mut num)?;
                if l.axis {
                    drawn.style = Some(AXIS.into());
                }
                parts[k].push(drawn);
            }
        }
        let main = std::mem::take(&mut parts[0]);
        let guid = if f.guid.is_nil() { Guid::new() } else { f.guid };
        let mut s = FormSketch::new(Some(i), f.kind(), f.void, f.host, main, guid, self.sketch.chain);
        (s.from, s.to, s.material) = (expr_text(&f.from), expr_text(&f.to), f.material.clone());
        s.shown = shown;
        s.twist = f.twist;
        // Its sketch is on screen; its top and profiles wait.
        for (slot, lines) in s.parts.iter_mut().zip(parts).skip(1) {
            *slot = lines;
        }
        s.sync_depth();
        s.track();
        self.sketch.form = Some(s);
        self.selection.clear();
        // Every tool of slices 6 and 7 is put down: the canvas is the sketch's now.
        self.tool_down();
        self.dims.drop_tools();
        Ok(())
    }

    /// The draft with the form being sketched made of its lines as they are, unchecked, and its dimensions in effect (`extra` one more, a
    /// dimension waiting to be tried); and the form's place in it.
    pub fn sketch_family(&self, extra: Option<&FamilyDimension>) -> Result<(Family, usize), String> {
        let s = self.sketch.form.as_ref().ok_or_else(|| t("Nothing is being sketched.").to_string())?;
        let mut family = self.family().ok_or_else(|| t("There is no family.").to_string())?.clone();
        let values = self.sketch_values();
        let before = s.index.and_then(|i| family.forms.get(i)).cloned().unwrap_or_default();
        let form = s.sketched_form(&before, &values);
        let at = match s.index.filter(|i| *i < family.forms.len()) {
            Some(i) => {
                family.forms[i] = form;
                i
            }
            None => {
                family.forms.push(form);
                family.forms.len() - 1
            }
        };
        let mut dimensions = s.dimensions(&family.dimensions);
        dimensions.extend(extra.cloned());
        family.dimensions = dimensions;
        Ok((family, at))
    }

    /// Finish Edit Mode: the lines checked as the core checks a sketch, and the form they make put in the draft (a new one last, an
    /// edited one where it was, keeping its id and GUID) with the dimensions made while sketching, as one `family` command: one step of
    /// the document's history. The form is selected. Refused, saying what to fix (the lines it is about in red, the part they are in on
    /// screen), the draft is as it was and the sketch stays open.
    pub fn finish_sketch(&mut self, units: Units) -> Result<(), String> {
        // A Sweep of a profile family (`sweep.family`) has no profile lines of its own: the family is its profile.
        let of_family = self.sketch.form.as_ref().and_then(|s| s.index).is_some_and(|i| {
            self.family().and_then(|f| f.forms.get(i)).is_some_and(|f| f.sweep.as_ref().is_some_and(|w| w.family.is_some()))
        });
        match self.sketch.form.as_mut() {
            Some(s) => s.check(units, of_family)?,
            None => return Ok(()),
        }
        let (family, at) = self.sketch_family(None)?;
        let mut patch = json!({"forms": family.forms});
        if self.sketch.form.as_ref().is_some_and(|s| !s.dims.is_empty()) {
            patch["dimensions"] = json!(family.dimensions);
        }
        self.edit(patch)?;
        self.sketch.form = None;
        self.selection.apply(&[Picked::Form(at)], How::Replace);
        Ok(())
    }

    /// Cancel Edit Mode: the lines and the dimensions made while sketching dropped, the draft as it was; the form it was of is selected.
    pub fn cancel_sketch(&mut self) {
        if let Some(i) = self.sketch.form.take().and_then(|s| s.index) {
            self.selection.apply(&[Picked::Form(i)], How::Replace);
        }
    }
}
