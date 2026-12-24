//! What a front end asks while areas are drawn: the loop under the cursor, where loops are broken, which have no area in them,
//! and the line a click on a wall would lay. Each is made once for a model and then asked by point, so the loops aren't found
//! again as the mouse moves; none of it changes the model, and none of it is printed.

use super::*;

/// The most gaps closed one at a time, to find the one that matters.
const MAX_TRIED: usize = 16;

/// The loops of one set's area lines on one level, as the model was when it was made.
pub struct Look {
    loops: Rc<Loops>,
    /// The closed rings round the outside of the building.
    building: Vec<Vec<P2>>,
    lines: Vec<(P2, P2, usize)>,
    /// The lines off the walls they were taken from.
    off: Vec<(Id, Vec<(P2, P2)>)>,
    open: Vec<(Id, P2)>,
    shared: Vec<(Id, Id)>,
    empty: OnceCell<Vec<LoopAt>>,
    gaps: OnceCell<Vec<(P2, P2)>>,
}

/// A loop of area lines: what it covers, a point inside it, and the area in it, if there is one.
#[derive(Clone, Debug, PartialEq)]
pub struct LoopAt {
    pub region: Region,
    pub inside: P2,
    pub area: Option<Id>,
}

impl Look {
    pub fn new(m: &Model, level: Guid, set: &str) -> Look {
        let areas = Areas::new(m);
        let loops = areas.loops(level, set);
        let (mut open, mut shared) = (Vec::new(), Vec::new());
        for &(id, p) in &loops.placed {
            match loops.first_at(p) {
                None => open.push((id, p)),
                Some((_, Some(first))) if first != id => shared.push((id, first)),
                Some(_) => {}
            }
        }
        let off = lines(m, level, set).filter(|(_, l)| on_wall(m, l) == Some(false)).map(|(id, l)| (id, segments(&l.curve))).collect();
        let lines = lines(m, level, set).enumerate().flat_map(|(k, (_, l))| segments(&l.curve).into_iter().map(move |(a, b)| (a, b, k)));
        let lines = lines.collect();
        Look { loops, building: footprint(m, level).rings, lines, off, open, shared, empty: OnceCell::new(), gaps: OnceCell::new() }
    }

    /// The loop round `p`: what an area placed there would cover, or the area there does. None where no loop closes round it.
    /// Its number, as a label writes it, is [`shown`] of its region's area.
    pub fn at(&self, p: P2) -> Option<LoopAt> {
        let (region, area) = self.loops.first_at(p)?;
        Some(LoopAt { region: whole(region), inside: p, area })
    }

    /// The areas no loop closes round, which have no number.
    pub fn open(&self) -> Vec<Id> {
        self.open.iter().map(|(id, _)| *id).collect()
    }

    /// The areas in a loop that has one already, each with the one it counts for.
    pub fn shared(&self) -> &[(Id, Id)] {
        &self.shared
    }

    /// The lines no longer on the walls they were taken from, which moved or changed type since.
    pub fn off_walls(&self) -> Vec<Id> {
        self.off.iter().map(|(id, _)| *id).collect()
    }

    /// The areas with a line round them that is off its wall: their number is what it was before the wall moved.
    pub fn out_of_date(&self) -> Vec<Id> {
        if self.off.is_empty() {
            return Vec::new();
        }
        let off: Vec<(P2, P2)> = self.off.iter().flat_map(|(_, segs)| segs.iter().copied()).collect();
        let on_one = |(a, b): (P2, P2)| {
            let middle = (a + b) * 0.5;
            off.iter().any(|(c, d)| geom::dist_to_segment(middle, *c, *d) <= TOL)
        };
        let old = |&(id, p): &(Id, P2)| match self.loops.first_at(p) {
            Some((g, Some(first))) if first == id => {
                std::iter::once(&g.outer).chain(&g.holes).flat_map(|r| geom::ring_edges(r)).any(on_one).then_some(id)
            }
            _ => None,
        };
        self.loops.placed.iter().filter_map(old).collect()
    }

    /// The loops inside the building with no area in them: left so on purpose over a stair or a room open to below, floor that
    /// is counted nowhere otherwise.
    pub fn empty(&self) -> &[LoopAt] {
        self.empty.get_or_init(|| {
            let faces = self.loops.faces.regions(TOL).into_iter();
            faces
                .filter(|g| !self.loops.placed.iter().any(|(_, p)| crate::model::region_holds(g, *p)))
                .filter_map(|g| {
                    let inside = geom::inner_point(&g)?;
                    let built = self.building.iter().any(|r| geom::contains(r, inside));
                    built.then(|| LoopAt { region: whole(g), inside, area: None })
                })
                .collect()
        })
    }

    /// Where the loops round the open areas are broken: from a line's loose end to what it would meet, straight on from it or
    /// the nearest other end. Where closing them all still closes no loop round an area, every loose end's.
    pub fn gaps(&self) -> &[(P2, P2)] {
        self.gaps.get_or_init(|| {
            if self.open.is_empty() {
                return Vec::new();
            }
            let all = self.breaks();
            let lines: Vec<(P2, P2)> = self.lines.iter().map(|(a, b, _)| (*a, *b)).collect();
            let with = |gaps: &[(P2, P2)]| geom::Faces::new(geom::faces(&[&lines[..], gaps].concat(), TOL));
            // Closing one is often enough, the shortest that is: what a stray line's tip would meet is then no gap.
            let mut each = all.clone();
            each.sort_by(|a, b| a.0.dist(a.1).total_cmp(&b.0.dist(b.1)));
            let few = each.len() <= MAX_TRIED && lines.len() <= MAX_LINES / 5;
            let each: Vec<_> = each.into_iter().filter(|_| few).map(|g| (g, with(&[g]))).collect();
            let faces = with(&all);
            let mut on: Vec<(P2, P2)> = Vec::new();
            for (_, p) in &self.open {
                if let Some((g, _)) = each.iter().find(|(_, f)| f.region_in(*p, TOL).is_some()) {
                    on.push(*g);
                    continue;
                }
                let Some(g) = faces.region_in(*p, TOL) else { return all };
                let round = |(a, b): &(P2, P2)| {
                    let middle = (*a + *b) * 0.5;
                    std::iter::once(&g.outer)
                        .chain(&g.holes)
                        .flat_map(|r| geom::ring_edges(r))
                        .any(|(c, d)| geom::dist_to_segment(middle, c, d) <= TOL)
                };
                on.extend(all.iter().filter(|s| round(s)));
            }
            let mut out: Vec<(P2, P2)> = Vec::new();
            for s in on {
                if !out.contains(&s) {
                    out.push(s);
                }
            }
            out
        })
    }

    /// From each loose end, the shortest way to close the loop there. An end a little way past a crossing is no loose end.
    fn breaks(&self) -> Vec<(P2, P2)> {
        // Each line's ends, with the way it runs out of them.
        let mut tips: Vec<(P2, P2, usize)> = Vec::new();
        for run in self.lines.chunk_by(|a, b| a.2 == b.2) {
            let (Some(first), Some(last)) = (run.first(), run.last()) else { continue };
            if first.0.dist(last.1) > TOL {
                tips.push((first.0, (first.0 - first.1).unit(), first.2));
                tips.push((last.1, (last.1 - last.0).unit(), last.2));
            }
        }
        let others = |k: usize| self.lines.iter().filter(move |s| s.2 != k);
        let crossing = |p: P2, way: P2, (c, d): (P2, P2)| {
            let x = geom::line_intersection(p, p + way * 1000.0, c, d)?;
            (x.is_finite() && geom::dist_to_segment(x, c, d) <= TOL).then(|| ((x - p).dot(way), x))
        };
        let loose: Vec<(P2, P2, usize)> = tips
            .iter()
            .copied()
            .filter(|&(p, way, k)| {
                // The corner a short line starts at is not one it runs past.
                let start = tips.iter().find(|e| e.2 == k && e.0 != p).map(|e| e.0);
                !others(k).any(|&(c, d, _)| {
                    geom::dist_to_segment(p, c, d) <= TOL
                        || crossing(p, way, (c, d)).is_some_and(|(on, x)| {
                            (-MAX_STEP..=TOL).contains(&on)
                                && start.is_none_or(|s| s.dist(x) > TOL)
                                && self.lines.iter().any(|&(a, b, j)| j == k && geom::dist_to_segment(x, a, b) <= TOL)
                        })
                })
            })
            .collect();
        let mut out: Vec<(P2, P2)> = Vec::new();
        for (i, &(p, way, k)) in loose.iter().enumerate() {
            let ahead = others(k).filter_map(|&(c, d, _)| crossing(p, way, (c, d))).filter(|(on, _)| *on > TOL).map(|(_, x)| x);
            // Never back along itself, unless it is one line that all but comes round.
            let bent = self.lines.iter().filter(|s| s.2 == k).count() > 1;
            let ends = loose.iter().enumerate().filter(|(j, e)| *j != i && (e.2 != k || bent)).map(|(_, e)| e.0);
            // And where another line ends on something else, unless that is this line itself.
            let held = tips.iter().filter(|e| e.2 != k).map(|e| e.0);
            let held = held.filter(|q| !self.lines.iter().any(|&(a, b, j)| j == k && geom::dist_to_segment(*q, a, b) <= TOL));
            // The nearest, sooner straight on or square to the line than askew: a missing side is seldom a diagonal.
            let cost = |q: &P2| {
                let to = (*q - p).unit();
                q.dist(p) * (1.0 + 2.0 * (way.cross(to) * way.dot(to)).abs())
            };
            let Some(to) = ahead.chain(ends).chain(held).min_by(|a, b| cost(a).total_cmp(&cost(b))) else { continue };
            if !out.contains(&(to, p)) {
                out.push((p, to));
            }
        }
        out
    }
}

/// `g` without the lines that run into it and stop.
fn whole(g: Region) -> Region {
    Region { outer: without_spurs(g.outer), holes: g.holes.into_iter().map(without_spurs).collect() }
}

/// Which side of a wall its line is taken from: the one `toward` is on, else the one that faces out of the building; `flip`, the
/// other one.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Side {
    pub toward: Option<P2>,
    pub flip: bool,
}

/// The line a click would lay on a wall, or a short one of no wall that closes a step between two.
#[derive(Clone, Debug, PartialEq)]
pub struct Strip {
    pub curve: Curve,
    pub wall: Option<Id>,
    /// Whether the set has that line there already, so a click adds nothing.
    pub there: bool,
    /// Whether the wall has no structural layer, so that the line is on its finish face.
    pub no_studs: bool,
}

/// The lines walls would give a set on a level, before any is laid: what `area_line` takes, and what a tool shows of it.
pub struct WallLines {
    level: Guid,
    set: String,
    /// Whether the left side of each wall on the building's outline faces out, found when first asked.
    facing: OnceCell<BTreeMap<Id, bool>>,
}

impl WallLines {
    pub fn new(_: &Model, level: Guid, set: &str) -> WallLines {
        WallLines { level, set: set.to_string(), facing: OnceCell::new() }
    }

    /// The line of wall `id` on `face`, `offset` mm out from it. `m` is the model it was made of.
    pub fn strip(&self, m: &Model, id: Id, face: Face, offset: f64, side: Side) -> Option<Strip> {
        self.taken(m, id, face, offset, side).map(|t| self.shown(m, t, false))
    }

    /// The lines round the outside of the building. An error where its walls close no loop.
    pub fn exterior(&self, m: &Model, face: Face, offset: f64) -> Result<Vec<Strip>, String> {
        Ok(self.outside(m, face, offset)?.into_iter().map(|t| self.shown(m, t, true)).collect())
    }

    pub(crate) fn taken(&self, m: &Model, id: Id, face: Face, offset: f64, side: Side) -> Option<Taken> {
        let w = m.wall(id)?;
        // A wall on the building's outline faces out of it, whichever way round it was drawn.
        let left = match side.toward {
            Some(q) => Axis::of(w).project(q).1 >= walls::centre(m, w),
            None => self.facing.get_or_init(|| facing(m, self.level)).get(&id).copied().unwrap_or(true),
        };
        from_wall(m, id, if left != side.flip { face } else { face.flipped() }, offset)
    }

    pub(crate) fn outside(&self, m: &Model, face: Face, offset: f64) -> Result<Vec<Taken>, String> {
        let mut made = exterior(m, self.level, face, offset)?;
        let there: Vec<(Id, &AreaLine)> = lines(m, self.level, &self.set).collect();
        for t in &mut made {
            // A wall whose line was flipped keeps it on that face: it isn't given a second one on this.
            let Some((p, w)) = t.picked.and_then(|p| Some((p, m.wall(p.wall)?))) else { continue };
            let axis = Axis::of(w);
            let span = |c: &Curve| {
                let (a, b) = (axis.project(c.start()).0, axis.project(c.end()).0);
                (a.min(b), a.max(b))
            };
            let (from, to) = span(&t.curve);
            let along = |f: Face| {
                there.iter().any(|(_, l)| {
                    let (a, b) = span(&l.curve);
                    l.picked.is_some_and(|q| q.wall == p.wall && q.face == f && (q.offset - p.offset).abs() <= 1e-6)
                        && b.min(to) - a.max(from) > TOL
                })
            };
            if p.face == p.face.flipped() || along(p.face) || !along(p.face.flipped()) {
                continue;
            }
            let line = AreaLine { level: self.level, set: self.set.clone(), curve: t.curve.clone(), picked: t.picked };
            if let Some(id) = m.elements.id(p.wall)
                && let Ok(other) = flipped(m, id, &line)
            {
                *t = other;
            }
        }
        Ok(made)
    }

    fn shown(&self, m: &Model, t: Taken, exterior: bool) -> Strip {
        let (curve, picked) = (t.curve.clone(), t.picked);
        let wall = picked.and_then(|p| m.elements.id(p.wall));
        let no_studs = picked.is_some_and(|p| m.wall(p.wall).is_some_and(|w| no_studs(m, w, p.face)));
        let r = retake(m, self.level, &self.set, vec![t], exterior, &Spans::new());
        Strip { curve, wall, there: r.there > 0 && r.new.is_empty(), no_studs }
    }
}

/// The names areas of `set` have, each as first spelled, with the type a new area of that name takes; by name.
pub fn names(m: &Model, set: &str) -> Vec<(String, String)> {
    let mut out: BTreeMap<String, (String, String)> = BTreeMap::new();
    for id in m.lookup().rare("area") {
        if let Some(Element::Area(a)) = m.elements.get(id)
            && a.set(m) == Some(set)
        {
            let name = a.name.trim();
            out.entry(name.to_lowercase()).or_insert_with(|| (name.to_string(), a.type_name.clone()));
        }
    }
    out.into_values().collect()
}

/// The area plans of `set` on `level`, dependent views left out.
pub fn plans(m: &Model, level: Guid, set: &str) -> Vec<Id> {
    let look = m.lookup();
    let of = |id: &Id| {
        matches!(m.elements.get(*id), Some(Element::PlanView(v))
            if v.level == level && v.parent.is_none() && v.area_set.as_deref() == Some(set))
    };
    look.rare("planview").filter(of).collect()
}

/// The areas that deleting `gone` (area lines, and any areas going with them) would leave in one loop: each that would then have
/// no number, with the one that keeps the loop. To keep the other, delete the one that has it along with the lines.
pub fn gone_together(m: &Model, gone: &[Id]) -> Vec<(Id, Id)> {
    let mut of: BTreeSet<(Guid, &str)> = BTreeSet::new();
    for id in gone {
        if let Some(Element::AreaLine(l)) = m.elements.get(*id) {
            of.insert((l.level, l.set.as_str()));
        }
    }
    let gone: BTreeSet<Id> = gone.iter().copied().collect();
    let mut out = Vec::new();
    for (level, set) in of {
        let (now, then) = (Loops::find(m, level, set, &BTreeSet::new()), Loops::find(m, level, set, &gone));
        let first = |l: &Loops, p: P2| l.first_at(p).and_then(|(_, id)| id);
        for &(id, p) in &then.placed {
            if let Some(other) = first(&then, p).filter(|o| *o != id)
                && first(&now, p).is_none_or(|o| o == id)
            {
                out.push((id, other));
            }
        }
    }
    out
}
