//! Profile families: a family of [`Category::Profile`] is a flat cross-section and nothing else, its `profile` lines and arcs
//! drawn in its own x and y (mm, numbers or formulas over its parameters) around its origin, closing into loops. The host's
//! face lies along its y axis and the shape stands out toward +x, away from the host, so every user of a profile places it
//! the same way. A profile carries no material: whatever sweeps it names one.
//!
//! A profile is never placed, built or drawn by itself. A family loads one as a nested family (`nest`) and a Sweep names it
//! in place of a profile of its own lines ([`ProfileUse`], `sweep.family`): the profile's type, its parameters set by numbers
//! or by formulas over the host's, and where its origin goes on the profile plane (an offset, an angle about the origin, a
//! flip across its y axis). Its loops are worked out for that type and swept as a sketched profile's are
//! ([`forms::sweep`]), so one profile drawn once is the same wherever it is swept, and changing it changes every sweep.

use super::*;
use crate::geom::Region;
use crate::ids::Guid;
use crate::model::TOL;

/// What a profile family's dimensions name its outline by, the same in every profile family, as a datum's GUID is: a line of
/// the outline is `DimRef::Sketch(PROFILE_SKETCH, line)` (`{"profile": line}` in JSON), a point of one
/// `DimRef::Point(PROFILE_SKETCH, line, spot)`. Its lines are dimensioned, aligned and locked to the family's reference planes
/// and labelled with its parameters as a form's sketch is ([`Family::profile_twin`]).
pub const PROFILE_SKETCH: Guid = Guid::from_u128(0x9e3c_0a10_1f0b_4d8c_8a5e_0000_0000_00b1);

/// One profile a tool may take: a type of a profile family, as every tool lists them ([`choices`]).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Choice {
    pub family: String,
    pub type_name: String,
}

impl Choice {
    pub fn new(family: impl Into<String>, type_name: impl Into<String>) -> Self {
        Self { family: family.into(), type_name: type_name.into() }
    }

    /// As a list shows it: `Family : Type`. Read back with [`named`], never by splitting it: a name may hold the separator.
    pub fn label(&self) -> String {
        label(&self.family, &self.type_name)
    }
}

/// How a profile family's type reads wherever one is shown or picked: `Family : Type`.
pub fn label(family: &str, type_name: &str) -> String {
    format!("{family} : {type_name}")
}

/// Every profile the project has, each type of each profile family, by family and type name: the one list every tool that
/// takes a profile picks from (a wall sweep, a fascia type, a mullion type, …). A profile is universal: nothing in a
/// family says which tool it is for, the template it was started from least of all, so no tool leaves one out; one not
/// drawn yet is listed too, and refused where it is used.
pub fn choices(m: &crate::model::Model) -> Vec<Choice> {
    m.families
        .iter()
        .filter(|(_, f)| f.is_profile())
        .flat_map(|(name, f)| f.types.keys().map(move |t| Choice::new(name.as_str(), t.as_str())))
        .collect()
}

/// Whether the project has profile `c`: what [`choices`] lists, asked without the list.
pub fn has(m: &crate::model::Model, c: &Choice) -> bool {
    m.families.get(&c.family).is_some_and(|f| f.is_profile() && f.types.contains_key(&c.type_name))
}

/// The profile [`Choice::label`] shows as `label`, where the project has it.
pub fn named(m: &crate::model::Model, label: &str) -> Option<Choice> {
    choices(m).into_iter().find(|c| c.label() == label)
}

#[cfg(test)]
thread_local! {
    static EVALS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How many times a profile's outline has been worked out on this thread: what a test reads to see it is kept.
#[cfg(test)]
pub(crate) fn evals() -> usize {
    EVALS.with(|n| n.get())
}

impl crate::model::Model {
    /// The outline of profile family `family`'s type `type_name`, with no host's values: kept until the families change
    /// ([`crate::derived::Derived::profile`]). None when there is no family of that name.
    pub(crate) fn profile_outline(&self, family: &str, type_name: &str) -> Option<crate::derived::Outline> {
        self.derived.profile(&self.families, family, type_name)
    }
}

/// A sweep's profile taken from a profile family the host nests (`sweep.family`): its type, its parameters (numbers, or
/// formulas over the host's), and where its origin goes on the profile plane: moved `offset` (x across, y up the plane), turned
/// `angle` degrees counter-clockwise about its origin and, when `flip`, mirrored across its y axis before both.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileUse {
    /// The nested profile family, by its name in the host.
    pub family: String,
    #[serde(rename = "type")]
    pub type_name: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, Expr>,
    #[serde(default, skip_serializing_if = "is_origin")]
    pub offset: [Expr; 2],
    #[serde(default, skip_serializing_if = "is_nought")]
    pub angle: Expr,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub flip: bool,
}

fn is_nought(e: &Expr) -> bool {
    *e == Expr::Number(0.0)
}

fn is_origin(e: &[Expr; 2]) -> bool {
    e.iter().all(is_nought)
}

impl ProfileUse {
    /// Every formula of its own: its offset, its angle and its parameters' values, each with what it sets.
    pub fn exprs(&self) -> impl Iterator<Item = &Expr> {
        self.offset.iter().chain([&self.angle]).chain(self.params.values())
    }

    /// [`ProfileUse::exprs`], to change.
    pub fn exprs_mut(&mut self) -> impl Iterator<Item = &mut Expr> {
        self.offset.iter_mut().chain([&mut self.angle]).chain(self.params.values_mut())
    }
}

/// Where a profile stands on the plane it is swept from: flipped across y, turned `angle` degrees, then moved by `offset`.
#[derive(Clone, Copy, Debug)]
pub(super) struct Stand {
    pub offset: P2,
    pub angle: f64,
    pub flip: bool,
}

impl Stand {
    /// Where it puts point `p` of the profile.
    pub fn point(&self, p: P2) -> P2 {
        let (s, c) = self.angle.to_radians().sin_cos();
        let x = if self.flip { -p.0 } else { p.0 };
        P2(self.offset.0 + x * c - p.1 * s, self.offset.1 + x * s + p.1 * c)
    }
}

/// Points a profile ring is moved by: flipped across y, turned `angle` degrees, then moved by `offset`, a ring kept turning
/// the way it turned (a flip reverses it, so it is walked back).
pub(crate) fn placed(regions: Vec<Region>, offset: P2, angle: f64, flip: bool) -> Vec<Region> {
    let stand = Stand { offset, angle, flip };
    let at = |p: &P2| stand.point(*p);
    let ring = |r: &[P2]| -> Vec<P2> {
        let mut out: Vec<P2> = r.iter().map(at).collect();
        if flip {
            out.reverse();
        }
        out
    };
    regions.iter().map(|r| Region { outer: ring(&r.outer), holes: r.holes.iter().map(|h| ring(h)).collect() }).collect()
}

impl Family {
    /// Every sketch line it holds, each a part of the library: its forms' ([`Form::all_lines`]), then its profile's, then its
    /// regions'.
    pub fn sketch_lines(&self) -> impl Iterator<Item = &sketch::FormLine> {
        self.forms
            .iter()
            .flat_map(Form::all_lines)
            .chain(&self.profile)
            .chain(self.symbols.iter().filter_map(|y| y.fill.as_ref()).flat_map(|f| &f.sketch))
    }

    /// [`Family::sketch_lines`], to change.
    pub fn sketch_lines_mut(&mut self) -> impl Iterator<Item = &mut sketch::FormLine> {
        self.forms
            .iter_mut()
            .flat_map(Form::all_lines_mut)
            .chain(self.profile.iter_mut())
            .chain(self.symbols.iter_mut().filter_map(|y| y.fill.as_mut()).flat_map(|f| &mut f.sketch))
    }

    /// Whether it is a profile family.
    pub fn is_profile(&self) -> bool {
        self.category == Category::Profile
    }

    /// A profile family with an outline, as its dimensions are solved: the same family with its outline the sketch of one
    /// form, an extrusion on Ref. Level of GUID [`PROFILE_SKETCH`], so the profile's x and y are the plan's and every tool a
    /// form's sketch has (aligned, locked and labelled dimensions, EQ, Align) reaches its lines. Never stored or built; none
    /// for any other family, or a profile not drawn yet.
    pub fn profile_twin(&self) -> Option<Family> {
        if !self.is_profile() || self.profile.is_empty() {
            return None;
        }
        let mut f = self.clone();
        let sketch = std::mem::take(&mut f.profile);
        f.forms = vec![Form {
            guid: PROFILE_SKETCH,
            host: PlaneRef::Plane(REF_LEVEL),
            sketch,
            from: Expr::Number(0.0),
            to: Expr::Number(1.0),
            ..Form::default()
        }];
        Some(f)
    }

    /// A [`Family::profile_twin`] back as the profile family it stands for: its outline's form (GUID [`PROFILE_SKETCH`])
    /// its outline again, any other form left where it is (for `Family::check` to refuse).
    pub fn from_profile_twin(mut twin: Family) -> Family {
        if let Some(i) = twin.forms.iter().position(|f| f.guid == PROFILE_SKETCH) {
            twin.profile = twin.forms.remove(i).sketch;
        }
        twin
    }

    /// Revit's Convert Lines in a profile family: each line of `guids` the other kind, a profile line (built, the outline)
    /// a symbolic line (drawn where a sweep is cut square, never built), and a symbolic line or arc a profile line. A line's
    /// numbers and formulas are kept; an arc's are worked out for `values` (a profile line's arc is its ends and turn, a
    /// symbol's its centre and angles). Its new profile lines and symbols, each new line a GUID of its own, the outline's
    /// first (for `family`, which checks the whole), and how many became symbolic and how many profile lines; refused,
    /// saying why, where it isn't a profile, a GUID names none of its lines, or a symbol is a text, a dot or a fill.
    pub fn converted_lines(
        &self,
        guids: &[Guid],
        values: &BTreeMap<String, Val>,
    ) -> Result<(Vec<sketch::FormLine>, Vec<Symbol>, usize, usize), String> {
        if !self.is_profile() {
            return Err("only a profile family has profile lines to convert; its symbolic lines stay symbolic".into());
        }
        let wanted: BTreeSet<Guid> = guids.iter().copied().collect();
        let found: BTreeSet<Guid> =
            self.profile.iter().map(|l| l.guid).chain(self.symbols.iter().map(|y| y.guid)).filter(|g| wanted.contains(g)).collect();
        if let Some(g) = wanted.iter().find(|g| !found.contains(g)) {
            return Err(format!("{g} is none of its profile lines or symbolic lines"));
        }
        let n = |e: &Expr| number(e, values, &mut HashMap::new());
        let (mut profile, mut symbols, mut made_lines, mut made_symbols) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for l in &self.profile {
            if !wanted.contains(&l.guid) {
                profile.push(l.clone());
                continue;
            }
            let mut y = Symbol { guid: Guid::new(), ..Symbol::default() };
            match &l.curve {
                sketch::FormCurve::Line { start, end, turn: None } => y.line = vec![start.clone(), end.clone()],
                sketch::FormCurve::Line { start, end, turn: Some(turn) } => {
                    let (a, b, t) = (P2(n(&start[0])?, n(&start[1])?), P2(n(&end[0])?, n(&end[1])?), n(turn)?);
                    let (d, half) = (b - a, (t / 2.0).to_radians());
                    let length = d.length();
                    if length <= TOL || half.sin().abs() <= 1e-9 {
                        return Err(format!("its arc {} turns {t} degrees between ends {length} mm apart", l.guid));
                    }
                    // The centre off the chord's middle, to its left for an arc turning counter-clockwise.
                    let off = length / (2.0 * half.tan());
                    let c = P2((a.0 + b.0) / 2.0 - d.1 / length * off, (a.1 + b.1) / 2.0 + d.0 / length * off);
                    let from = (a.1 - c.1).atan2(a.0 - c.0).to_degrees();
                    let r = |x: f64| Expr::Number((x * 1e9).round() / 1e9);
                    y.arc = Some(Curve { centre: [r(c.0), r(c.1)], radius: r(a.dist(c)), from: r(from), to: r(from + t) });
                }
                sketch::FormCurve::Circle { centre, radius } => {
                    y.arc =
                        Some(Curve { centre: centre.clone(), radius: radius.clone(), from: Expr::Number(0.0), to: Expr::Number(360.0) });
                }
                bent => y.curve = super::linework::SymbolCurve::new(bent.clone()).map(Box::new),
            }
            made_symbols.push(y);
        }
        let line = |curve| sketch::FormLine { id: Default::default(), guid: Guid::new(), curve, axis: false };
        for (i, y) in self.symbols.iter().enumerate() {
            if !wanted.contains(&y.guid) {
                symbols.push(y.clone());
                continue;
            }
            let kind = if y.text.is_some() {
                "a text"
            } else if y.dot.is_some() {
                "a dot"
            } else if y.fill.is_some() {
                "a filled region"
            } else {
                ""
            };
            if !kind.is_empty() {
                return Err(format!("symbol {} is {kind}: only symbolic lines, arcs and curves convert to profile lines", i + 1));
            }
            for w in y.line.windows(2) {
                made_lines.push(line(sketch::FormCurve::Line { start: w[0].clone(), end: w[1].clone(), turn: None }));
            }
            if let Some(c) = &y.curve {
                made_lines.push(line(c.shape().clone()));
            }
            if let Some(c) = &y.arc {
                let (from, to) = (n(&c.from)?, n(&c.to)?);
                if (to - from).abs() >= 360.0 - 1e-9 {
                    made_lines.push(line(sketch::FormCurve::Circle { centre: c.centre.clone(), radius: c.radius.clone() }));
                } else {
                    let (o, r) = (P2(n(&c.centre[0])?, n(&c.centre[1])?), n(&c.radius)?);
                    let at = |deg: f64| {
                        let (s, k) = deg.to_radians().sin_cos();
                        let q = |x: f64| Expr::Number((x * 1e9).round() / 1e9);
                        [q(o.0 + r * k), q(o.1 + r * s)]
                    };
                    made_lines.push(line(sketch::FormCurve::Line { start: at(from), end: at(to), turn: Some(Expr::Number(to - from)) }));
                }
            }
        }
        let (to_symbolic, to_profile) = (made_symbols.len(), self.symbols.len() - symbols.len());
        profile.extend(made_lines);
        symbols.extend(made_symbols);
        // What's left of the outline must still close into loops: said here, in a user's words, rather than as the sketch's.
        if !profile.is_empty() {
            let mut read = HashMap::new();
            let mut num = |e| number(e, values, &mut read);
            if forms::profile_loops(&profile, "profile", &mut num).is_err() {
                let these = if guids.len() == 1 { "this line" } else { "these lines" };
                return Err(format!(
                    "converting {these} would leave its outline open: a profile's lines close into loops. Convert every line of a \
                     loop together, or draw the lines that close it first"
                ));
            }
        }
        Ok((profile, symbols, to_symbolic, to_profile))
    }

    /// Each line of this profile twin's outline (the form [`PROFILE_SKETCH`]) as it is drawn for `values`, its formulas and
    /// locks worked out: its GUID and its points in plan, an arc's as straight pieces. What a view picks one line by.
    pub fn profile_lines_drawn(&self, values: &BTreeMap<String, Val>) -> Vec<(Guid, Vec<P2>)> {
        let Ok(flexed) = self.flexed(values) else { return Vec::new() };
        let Some(form) = flexed.forms.iter().find(|f| f.guid == PROFILE_SKETCH) else { return Vec::new() };
        let mut read = HashMap::new();
        let mut out = Vec::new();
        for l in &form.sketch {
            let mut num = |e| number(e, values, &mut read);
            if let Ok(drawn) = l.curve(&mut num) {
                out.push((l.guid, sketch::chorded(&drawn).points()));
            }
        }
        out
    }

    /// Its outline's lines: the profile's, or, in its twin, the sketch of the form [`PROFILE_SKETCH`].
    fn outline_lines(&self) -> &[sketch::FormLine] {
        if !self.profile.is_empty() {
            return &self.profile;
        }
        self.forms.iter().find(|f| f.guid == PROFILE_SKETCH).map_or(&[], |f| f.sketch.as_slice())
    }

    /// Its symbolic lines carried with its outline as `flexed`, this profile (or its twin) with its dimensions and locks
    /// solved, has moved it: a point drawn as numbers on a corner of the outline stays on that corner, and one on a
    /// reference plane of its own that moved goes with the plane. A point drawn by a formula is the formula's; an arc, a
    /// curve, a text, a dot or a fill stays where it is drawn.
    pub(crate) fn symbols_following(&self, flexed: &Family, values: &BTreeMap<String, Val>) -> Vec<Symbol> {
        // Within a thousandth of a millimetre: a drawing's points rounded as a file keeps them.
        const ON: f64 = 1e-3;
        let ends = |lines: &[sketch::FormLine]| -> Vec<(Guid, P2, P2)> {
            lines
                .iter()
                .filter_map(|l| match &l.curve {
                    sketch::FormCurve::Line { start, end, .. } => {
                        let n = |e: &Expr| number(e, values, &mut HashMap::new()).ok();
                        Some((l.guid, P2(n(&start[0])?, n(&start[1])?), P2(n(&end[0])?, n(&end[1])?)))
                    }
                    sketch::FormCurve::Circle { .. } => None,
                    _ => {
                        let c = l.curve(&mut |e| number(e, values, &mut HashMap::new())).ok()?.curve;
                        (!c.is_closed()).then(|| (l.guid, c.start(), c.end()))
                    }
                })
                .collect()
        };
        let (was, now) = (ends(self.outline_lines()), ends(flexed.outline_lines()));
        let corners: Vec<(P2, P2)> =
            was.iter().filter_map(|(g, a, b)| now.iter().find(|(h, ..)| h == g).map(|(_, c, d)| [(*a, *c), (*b, *d)])).flatten().collect();
        // The planes of its own that moved, drawn in plan: their traces as drawn, and by how much.
        let planes: Vec<(P2, P2, P2)> = self
            .planes
            .iter()
            .filter(|p| !p.level && !p.datum() && (p.up[2] - 1.0).abs() < 1e-9)
            .filter_map(|p| {
                let q = flexed.planes.iter().find(|q| q.guid == p.guid)?;
                let by = P2(q.start[0] - p.start[0], q.start[1] - p.start[1]);
                (by.length() > 0.0).then_some((P2(p.start[0], p.start[1]), P2(p.end[0], p.end[1]), by))
            })
            .collect();
        let carried = |q: P2| -> Option<P2> {
            if let Some((_, to)) = corners.iter().find(|(from, _)| from.dist(q) <= ON) {
                return Some(*to);
            }
            // Its distance from a trace's line, run past its ends.
            let off = |a: P2, b: P2| {
                let (d, e) = (b - a, q - a);
                let l = d.length();
                if l > 0.0 { (d.0 * e.1 - d.1 * e.0).abs() / l } else { a.dist(q) }
            };
            // Every moved plane it lies on carries it: a point where two cross goes with both.
            let on: Vec<P2> = planes.iter().filter(|(a, b, _)| off(*a, *b) <= ON).map(|(.., by)| *by).collect();
            (!on.is_empty()).then(|| on.iter().fold(q, |p, by| P2(p.0 + by.0, p.1 + by.1)))
        };
        let mut symbols = self.symbols.clone();
        for y in &mut symbols {
            for p in &mut y.line {
                if let [Expr::Number(x), Expr::Number(z)] = p
                    && let Some(to) = carried(P2(*x, *z))
                {
                    *p = [Expr::Number(to.0), Expr::Number(to.1)];
                }
            }
        }
        symbols
    }

    /// The line of this profile twin's outline passing nearest `at` (plan millimetres), within `reach`.
    pub fn profile_line_at(&self, values: &BTreeMap<String, Val>, at: P2, reach: f64) -> Option<Guid> {
        self.profile_lines_drawn(values)
            .into_iter()
            .filter_map(|(g, pts)| {
                let d = pts.windows(2).map(|w| crate::geom::dist_to_segment(at, w[0], w[1])).fold(f64::INFINITY, f64::min);
                (d <= reach).then_some((d, g))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, g)| g)
    }

    /// Its profile's loops for its type `type_name`, its parameters seeded by `seeds`: each outline counter-clockwise with
    /// its holes clockwise. Refused, saying why, where it isn't a profile family, the type isn't its, or the lines don't close
    /// into loops with area.
    pub fn profile_regions(&self, type_name: &str, seeds: &BTreeMap<String, Val>) -> Result<Vec<Region>, String> {
        self.profile_rings(type_name, seeds).map(|(regions, _)| regions)
    }

    /// [`Family::profile_regions`], with the line each edge of each ring is of ([`forms::profile_loops`]).
    fn profile_rings(&self, type_name: &str, seeds: &BTreeMap<String, Val>) -> Result<forms::Loops, String> {
        if !self.is_profile() {
            return Err("it isn't a profile family (`category: profile`)".into());
        }
        #[cfg(test)]
        EVALS.with(|n| n.set(n.get() + 1));
        let values = self.values_seeded(type_name, &BTreeMap::new(), DEFAULT_WALL, seeds)?;
        // Its dimensions solved for the type: its lines where they hold them (`profile_twin`).
        let flexed = self.flexed(&values).map_err(|e| e.to_string())?;
        let mut read = HashMap::new();
        let lines: &[sketch::FormLine] = &flexed.profile;
        let mut num = |e| number(e, &values, &mut read);
        let (regions, edges) = forms::profile_loops(lines, "profile", &mut num)?;
        let area: f64 = regions.iter().map(Region::area).sum();
        if !area.is_finite() || area.abs() <= TOL * TOL {
            return Err("its profile has no area".into());
        }
        Ok((regions, edges))
    }

    /// The loops of the profile family a sweep of it names (`u`), sized for the host's `values` and placed on the sweep's
    /// profile plane by its offset, angle and flip.
    pub fn used_profile(&self, u: &ProfileUse, values: &BTreeMap<String, Val>) -> Result<Vec<Region>, String> {
        self.used_loops(u, values).map(|(regions, _)| regions)
    }

    /// The profile family a sweep of it names (`u`), its values for the host's `values`, and where it stands.
    pub(super) fn profile_used(
        &self,
        u: &ProfileUse,
        values: &BTreeMap<String, Val>,
    ) -> Result<(&Family, BTreeMap<String, Val>, Stand), String> {
        let (nested, seeds) = self.profile_seeds(u, values)?;
        Ok((nested, nested.values_seeded(&u.type_name, &BTreeMap::new(), DEFAULT_WALL, &seeds)?, self.profile_stand(u, values)?))
    }

    /// [`Family::used_profile`], with the profile family's line each edge of each ring is of.
    pub(super) fn used_loops(&self, u: &ProfileUse, values: &BTreeMap<String, Val>) -> Result<forms::Loops, String> {
        let (nested, seeds) = self.profile_seeds(u, values)?;
        let (regions, mut edges) = nested.profile_rings(&u.type_name, &seeds).map_err(|e| format!("profile `{}`: {e}", u.family))?;
        let Stand { offset, angle, flip } = self.profile_stand(u, values)?;
        if flip {
            // Its rings run the other way: so do their edges, the one that closes each last again.
            for ring in edges.iter_mut().filter(|r| !r.is_empty()) {
                ring.reverse();
                ring.rotate_left(1);
            }
        }
        Ok((placed(regions, offset, angle, flip), edges))
    }

    /// The profile family `u` names and what its parameters are seeded by, of the host's `values`.
    fn profile_seeds(&self, u: &ProfileUse, values: &BTreeMap<String, Val>) -> Result<(&Family, BTreeMap<String, Val>), String> {
        let nested =
            self.nested_family(&u.family).ok_or_else(|| format!("its profile `{}` isn't a family it nests: `nest` it first", u.family))?;
        Ok((&nested.family, self.seeds(&u.params, &u.family, &nested.family, values, false)?))
    }

    /// Where `u` puts its profile, of the host's `values`.
    fn profile_stand(&self, u: &ProfileUse, values: &BTreeMap<String, Val>) -> Result<Stand, String> {
        let mut read = HashMap::new();
        let x = number(&u.offset[0], values, &mut read)?;
        let y = number(&u.offset[1], values, &mut read)?;
        let angle = number(&u.angle, values, &mut read)?;
        for (what, v) in [("offset", x), ("offset", y), ("angle", angle)] {
            if !v.is_finite() || v.abs() > MAX_COORD {
                return Err(format!("its profile's {what} is {v}: a number within the model's limits"));
            }
        }
        Ok(Stand { offset: P2(x, y), angle, flip: u.flip })
    }

    /// Why its profile, or a sweep's use of a profile, can't be, if it can't: a profile family has its profile and nothing a
    /// component has, every type making loops with area; any other family has no profile lines, and its sweeps name profile
    /// families it nests, of their types.
    pub(super) fn check_profiles(&self) -> Result<(), String> {
        if self.is_profile() {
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
                    return Err(format!("a profile family is a cross-section alone: it has no `{what}`; draw it as `profile` lines"));
                }
            }
            if self.profile.len() > sketch::MAX_SKETCH {
                return Err(format!("its profile has {} lines, more than {}", self.profile.len(), sketch::MAX_SKETCH));
            }
            // An empty profile is one being drawn: it is refused where it is swept, not here.
            if !self.profile.is_empty() {
                for t in self.types.keys() {
                    self.profile_regions(t, &BTreeMap::new()).map_err(|e| format!("type `{t}`: {e}"))?;
                }
            }
        } else if !self.profile.is_empty() {
            return Err("only a profile family (`category: profile`) has `profile` lines; a form's profile is its own".into());
        }
        for (i, form) in self.forms.iter().enumerate() {
            let who = format!("form {}", i + 1);
            for u in form.sweep.iter().flat_map(forms::Swept::families) {
                let nested = self
                    .nested_family(&u.family)
                    .ok_or_else(|| format!("{who}: its profile `{}` isn't a family it nests: `nest` it first", u.family))?;
                if !nested.family.is_profile() {
                    return Err(format!("{who}: `{}` isn't a profile family (`category: profile`), so it can't be swept", u.family));
                }
                if !nested.family.types.contains_key(&u.type_name) {
                    let names: Vec<&str> = nested.family.types.keys().map(String::as_str).collect();
                    return Err(format!("{who}: profile `{}` has no type `{}` (there are: {})", u.family, u.type_name, names.join(", ")));
                }
                for name in u.params.keys() {
                    if !nested.family.parameters.iter().any(|p| p.name == *name) {
                        return Err(format!("{who}: `{name}` isn't a parameter of profile `{}`", u.family));
                    }
                }
            }
        }
        // A profile is swept, never placed.
        if let Some(inst) = self.nested_instances.iter().find(|i| self.nested_family(&i.family).is_some_and(|n| n.family.is_profile())) {
            return Err(format!("nested `{}` is a profile family: a sweep's `sweep.family` names it, it isn't placed", inst.family));
        }
        Ok(())
    }
}

/// The templates a new profile family starts from (`family` with `template`), after Revit's profile templates: a blank one,
/// and ones whose notes say where the profile meets what it is drawn against. Each draws no outline and adds no plane: its
/// notes stand on the centre planes, which cross at the origin a sweep places, and are text, which a sweep's section never
/// draws ([`crate::walls::sweeps::symbolic`] draws lines only). The wording is BIMCraft's own.
pub const PROFILE_TEMPLATES: [&str; 6] =
    ["Profile", "Profile - Hosted", "Profile - Mullion", "Profile - Rail", "Profile - Reveal", "Profile - Stair Nosing"];

/// A template's notes' height, mm in the profile's own size, and how far they stand from the centre planes.
const NOTE: f64 = 6.0;
const OUT: f64 = 80.0;

/// `template` (one of [`PROFILE_TEMPLATES`], its case ignored) as its name and the `symbols` the `family` command takes:
/// its notes.
pub fn template_notes(template: &str) -> Result<(&'static str, serde_json::Value), String> {
    let Some(name) = PROFILE_TEMPLATES.iter().copied().find(|t| t.eq_ignore_ascii_case(template.trim())) else {
        return Err(format!("`template` is one of {}, not `{template}`", PROFILE_TEMPLATES.join(", ")));
    };
    let note = |x: f64, y: f64, value: &str, align: &str, valign: &str| serde_json::json!({"text": {"at": [x, y], "height": NOTE, "value": value, "align": align, "valign": valign}});
    let gap = NOTE / 2.0;
    let notes = match name {
        // The host on the left of its face, the vertical centre plane.
        "Profile - Hosted" => vec![
            note(gap, OUT, "Host Face", "left", "middle"),
            note(gap, -OUT, "Host Face", "left", "middle"),
            note(-2.0 * NOTE, OUT / 2.0, "Host", "right", "middle"),
            note(-2.0 * NOTE, -OUT / 2.0, "Host", "right", "middle"),
        ],
        // The wall on the right of its face: a reveal is cut into it.
        "Profile - Reveal" => vec![
            note(-gap, OUT, "Wall Face", "right", "middle"),
            note(-gap, -OUT, "Wall Face", "right", "middle"),
            note(2.0 * NOTE, OUT / 2.0, "Wall", "left", "middle"),
            note(2.0 * NOTE, -OUT / 2.0, "Wall", "left", "middle"),
        ],
        // The grid line at x = 0; the panels' plane at y = 0, the inside up. Center (Front/Back) names itself, as a datum.
        "Profile - Mullion" => vec![
            note(gap, OUT, "Center of Mullion", "left", "middle"),
            note(-OUT / 2.0, OUT / 2.0, "Interior", "right", "middle"),
            note(-OUT / 2.0, -OUT / 2.0, "Exterior", "right", "middle"),
            // In short lines beside the others, so the view fitted to the notes shows them as large as the other templates'
            // (one long line ran far out to the right and shrank them all).
            note(2.0 * NOTE, -OUT / 2.0, "Curtain panels stop", "left", "middle"),
            note(2.0 * NOTE, -OUT / 2.0 - 1.6 * NOTE, "where the outline", "left", "middle"),
            note(2.0 * NOTE, -OUT / 2.0 - 3.2 * NOTE, "crosses Center", "left", "middle"),
            note(2.0 * NOTE, -OUT / 2.0 - 4.8 * NOTE, "(Front/Back).", "left", "middle"),
        ],
        "Profile - Rail" => vec![note(gap, OUT, "Rail Centerline", "left", "middle"), note(OUT / 2.0, NOTE, "Rail Top", "left", "bottom")],
        // The stair below the tread and behind the riser; the nosing in front of the riser, under the tread.
        "Profile - Stair Nosing" => vec![
            note(OUT / 2.0, NOTE, "Tread Surface", "left", "bottom"),
            note(gap, -OUT, "Riser Face", "left", "middle"),
            note(-gap, -OUT / 2.0, "Draw the nosing in this quadrant", "right", "middle"),
        ],
        _ => Vec::new(),
    };
    Ok((name, serde_json::Value::Array(notes)))
}

/// A new profile family from `template` (one of [`PROFILE_TEMPLATES`]): its notes and one type, Standard, to begin with, as
/// the `family` command's `template` makes it. The Family Editor's New Family opens it.
pub fn template_family(template: &str) -> Result<Family, String> {
    let (_, notes) = template_notes(template)?;
    let f: Family = serde_json::from_value(serde_json::json!({"category": "profile", "symbols": notes, "types": {"Standard": {}}}))
        .map_err(|e| e.to_string())?;
    f.check(&|_| true)?;
    Ok(f)
}
