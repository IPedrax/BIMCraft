//! Area lines go where the walls they were taken from go. After a command that moved walls, or changed what they are made of,
//! what each line was on says what it is on now: an outline of the whole building is taken again as `area_line {walls:
//! "exterior"}` takes it, and any other line is carried along with its own wall.

use super::*;

/// The lines of one set on one level to be laid again: the building's outline, and those carried with their walls.
pub(crate) struct Again {
    pub level: Guid,
    pub set: String,
    pub outline: Vec<Taken>,
    pub carried: Vec<Taken>,
    /// Where on its wall each line is whose wall moved.
    pub spans: Spans,
}

/// A line that was on its wall and that the command left alone, with what it was taken from before and now.
struct Tied {
    id: Id,
    line: AreaLine,
    was: Picked,
    now: Picked,
}

/// Whether anything a wall's faces come from may differ between `before` and `m`.
fn walls_changed(m: &Model, before: &Model) -> bool {
    if !std::ptr::eq(&*m.types, &*before.types) && m.types.wall != before.types.wall {
        return true;
    }
    match m.elements.changed_since(&before.elements) {
        crate::ids::Changed::All => true,
        crate::ids::Changed::Ids(ids) => {
            let wall = |of: &Model, id: Id| matches!(of.elements.get(id), Some(Element::Wall(_)));
            ids.into_iter().any(|id| wall(m, id) || wall(before, id))
        }
    }
}

/// Whether `now` is `was` drawn from its other end, as flipping a wall leaves it: its left is what its right was.
fn turned(was: &crate::model::Wall, now: &crate::model::Wall) -> bool {
    was.start.dist(now.end) <= TOL && was.end.dist(now.start) <= TOL && was.start.dist(was.end) > TOL
}

/// What the lines of walls the command turned round are on now: the same side of the building, the wall's other face. Not of a wall
/// that is turned round where it stands because its building was mirrored about it: the building is on its other side then, and the
/// line stays on the face it was on.
pub(crate) fn turned_ties(m: &Model, before: &Model) -> Vec<(Id, Picked)> {
    if m.lookup().rare("arealine").next().is_none() || !walls_changed(m, before) {
        return Vec::new();
    }
    let walls = |p: &Picked| Some((before.wall(p.wall)?, m.wall(p.wall)?));
    let mirrored = |l: &AreaLine, this: (&crate::model::Wall, &crate::model::Wall)| {
        let others = lines(before, l.level, &l.set).filter_map(|(_, o)| walls(&o.picked?));
        others.filter(|(a, b)| a != b).any(|other| one_motion(&[this, other]).is_some_and(|w| w.mirrored))
    };
    let tie = |id: Id| {
        let (Some(Element::AreaLine(l)), Some(Element::AreaLine(old))) = (m.elements.get(id), before.elements.get(id)) else { return None };
        let p = l.picked.filter(|_| l == old)?;
        let this = walls(&p)?;
        (turned(this.0, this.1) && !mirrored(l, this)).then(|| {
            // On the centre line, what was out to one side is out to the other.
            let offset = if p.face == Face::Centre { -p.offset } else { p.offset };
            (id, Picked { face: p.face.flipped(), offset, ..p })
        })
    };
    m.lookup().rare("arealine").filter_map(tie).collect()
}

/// The area lines whose walls a command moved from under them, set by set, once [`turned_ties`] are seen to. Those already off their walls `before` it, and those
/// the command itself drew or changed, are left as they are.
pub(crate) fn follow(m: &Model, before: &Model) -> Vec<Again> {
    if m.lookup().rare("arealine").next().is_none() || !walls_changed(m, before) {
        return Vec::new();
    }
    let mut groups: BTreeMap<(Guid, String), Vec<Tied>> = BTreeMap::new();
    for id in m.lookup().rare("arealine") {
        let (Some(Element::AreaLine(l)), Some(Element::AreaLine(old))) = (m.elements.get(id), before.elements.get(id)) else { continue };
        let (Some(was), Some(now)) = (old.picked, l.picked) else { continue };
        if l.curve != old.curve || was.wall != now.wall || on_wall(before, old) != Some(true) || m.wall(now.wall).is_none() {
            continue;
        }
        groups.entry((l.level, l.set.clone())).or_default().push(Tied { id, line: l.clone(), was, now });
    }
    let moved = |t: &Tied| {
        let line = |of: &Model, p: &Picked| walls::face_line(of, of.elements.id(p.wall)?, p.face, p.offset);
        match (line(before, &t.was), line(m, &t.now)) {
            (Some(a), Some(b)) => !same_line(&a, &b),
            _ => false,
        }
    };
    let mut out = Vec::new();
    for ((level, set), tied) in groups {
        let gone: Vec<Tied> = tied.into_iter().filter(moved).collect();
        if gone.is_empty() {
            continue;
        }
        // The faces an outline may have been taken on: a wall drawn the other way round has its line on the other face.
        let mut kinds: Vec<(Face, f64)> = Vec::new();
        for t in &gone {
            for face in [t.was.face, t.was.face.flipped()] {
                if !kinds.iter().any(|(f, o)| *f == face && (*o - t.was.offset).abs() <= 1e-6) {
                    kinds.push((face, t.was.offset));
                }
            }
        }
        // The face most of them are on first: a line turned to its wall's other face is an exception to it.
        let there: Vec<&AreaLine> = lines(before, level, &set).map(|(_, l)| l).collect();
        let on = |&(face, offset): &(Face, f64)| {
            let made = exterior(before, level, face, offset).unwrap_or_default();
            let held = |t: &&Taken| there.iter().any(|l| t.picked.is_some() && l.picked == t.picked && same_line(&l.curve, &t.curve));
            made.iter().filter(held).count()
        };
        kinds.sort_by_cached_key(|k| std::cmp::Reverse(on(k)));
        let mut again = Again { level, set, outline: Vec::new(), carried: Vec::new(), spans: Spans::new() };
        again.spans = gone.iter().filter_map(|t| Some((t.id, stretch(m, before, t)?))).collect();
        let mut round: Vec<Guid> = Vec::new();
        for (face, offset) in kinds {
            let Some(old) = whole_outline(before, level, &again.set, face, offset) else { continue };
            if !gone.iter().any(|t| old.contains(&t.was.wall)) || round.iter().any(|w| old.contains(w)) {
                continue;
            }
            if let Ok(new) = WallLines::new(m, level, &again.set).outside(m, face, offset) {
                again.outline.extend(new);
                round.extend(old);
            }
        }
        let own = |t: &&Tied| {
            !again
                .outline
                .iter()
                .any(|o| o.picked.is_some_and(|p| p.wall == t.now.wall && p.face == t.now.face && (p.offset - t.now.offset).abs() <= 1e-6))
        };
        again.carried = gone.iter().filter(own).filter_map(|t| carried(m, before, t)).collect();
        out.push(again);
    }
    out
}

/// The walls of the outline of `level` on `face`, where `set` has all of it: taking it again draws nothing new. A wall's line may
/// run on past the outline, as one between a house and its garage does.
fn whole_outline(m: &Model, level: Guid, set: &str, face: Face, offset: f64) -> Option<Vec<Guid>> {
    let taken = WallLines::new(m, level, set).outside(m, face, offset).ok()?;
    let walls = taken.iter().filter_map(|t| Some(t.picked?.wall)).collect();
    retake(m, level, set, taken, true, &Spans::new()).new.is_empty().then_some(walls)
}

/// A turn (or a mirroring) about one point and a slide: how a wall went.
#[derive(Clone, Copy)]
pub(crate) struct Went {
    from: P2,
    to: P2,
    was: P2,
    now: P2,
    mirrored: bool,
}

impl Went {
    fn at(&self, q: P2) -> P2 {
        let d = q - self.from;
        let across = self.was.cross(d) * if self.mirrored { -1.0 } else { 1.0 };
        self.to + self.now * self.was.dot(d) + self.now.perp() * across
    }

    fn takes(&self, was: &crate::model::Wall, now: &crate::model::Wall) -> bool {
        // Mirrored, a wall is drawn from its other end, for its outside to stay out.
        let (a, b) = (self.at(was.start), self.at(was.end));
        a.dist(now.start) <= TOL && b.dist(now.end) <= TOL || a.dist(now.end) <= TOL && b.dist(now.start) <= TOL
    }
}

/// How `walls` went, each as it was and as it is, where one motion takes them all.
fn one_motion(walls: &[(&crate::model::Wall, &crate::model::Wall)]) -> Option<Went> {
    let &(first, moved) = walls.first()?;
    // Turned before mirrored: walls flipped where they stand went nowhere.
    [(false, false), (false, true), (true, false), (true, true)]
        .into_iter()
        .map(|(mirrored, swapped)| {
            let (to, end) = if swapped { (moved.end, moved.start) } else { (moved.start, moved.end) };
            Went { from: first.start, to, was: (first.end - first.start).unit(), now: (end - to).unit(), mirrored }
        })
        .find(|w| walls.iter().all(|(a, b)| w.takes(a, b)))
}

/// A line drawn by hand that went with a building: its curve now, and how the building went.
pub(crate) struct Along {
    pub id: Id,
    pub curve: Curve,
    went: Went,
}

/// The lines drawn by hand that a whole building took along, a porch's say: every wall the lines they hang together with were taken
/// from went by one motion. Where only some of those walls went, the drawn lines stay.
pub(crate) fn carried_drawn(m: &Model, before: &Model) -> Vec<Along> {
    let mut groups: BTreeSet<(Guid, &str)> = BTreeSet::new();
    for id in before.lookup().rare("arealine") {
        if let Some(Element::AreaLine(l)) = before.elements.get(id)
            && l.picked.is_none()
        {
            groups.insert((l.level, l.set.as_str()));
        }
    }
    let mut out = Vec::new();
    for (level, set) in groups {
        let all: Vec<(Id, &AreaLine)> = lines(before, level, set).collect();
        let segs: Vec<Vec<(P2, P2)>> = all.iter().map(|(_, l)| segments(&l.curve)).collect();
        // Nothing on this level moved, as after most edits.
        let still = |l: &AreaLine| l.picked.is_none_or(|p| before.wall(p.wall) == m.wall(p.wall));
        if all.iter().all(|(_, l)| still(l)) {
            continue;
        }
        let touch = |a: &[(P2, P2)], b: &[(P2, P2)]| {
            let near = |q: P2, (c, d): (P2, P2)| geom::dist_to_segment(q, c, d) <= TOL;
            a.iter().any(|&(p, q)| {
                b.iter().any(|&(c, d)| {
                    near(p, (c, d))
                        || near(q, (c, d))
                        || near(c, (p, q))
                        || near(d, (p, q))
                        || geom::line_intersection(p, q, c, d).is_some_and(|x| x.is_finite() && near(x, (p, q)) && near(x, (c, d)))
                })
            })
        };
        let mut left: Vec<usize> = (0..all.len()).collect();
        while let Some(first) = left.pop() {
            // The lines that hang together with this one.
            let mut together = vec![first];
            let mut k = 0;
            while let Some(of) = together.get(k).and_then(|i| segs.get(*i)) {
                let (more, rest) = left.into_iter().partition(|j| segs.get(*j).is_some_and(|s| touch(of, s)));
                left = rest;
                together.extend::<Vec<usize>>(more);
                k += 1;
            }
            let members: Vec<(Id, &AreaLine)> = together.iter().filter_map(|i| all.get(*i)).copied().collect();
            let walls: Option<Vec<_>> =
                members.iter().filter_map(|(_, l)| l.picked).map(|p| Some((before.wall(p.wall)?, m.wall(p.wall)?))).collect();
            let Some(went) = walls.and_then(|w| one_motion(&w)) else { continue };
            for (id, l) in members {
                let unchanged = matches!(m.elements.get(id), Some(Element::AreaLine(now)) if now == l);
                let curve = l.curve.map(|q| geom::micron(went.at(q)));
                // One that lands on itself, as on the line a house is mirrored about, went with the rest all the same.
                if l.picked.is_none() && unchanged {
                    out.push(Along { id, curve, went });
                }
            }
        }
    }
    out
}

/// The areas whose loop went as one, every wall round it moved, turned or mirrored alike, as a whole house is moved: each with where
/// its point and its label are now. Not those the command itself moved, nor one with a side drawn by hand that is
/// not among `drawn`, those that went along.
pub(crate) fn carried_areas(m: &Model, before: &Model, drawn: &[Along]) -> Vec<(Id, P2, Option<P2>)> {
    let all = Areas::new(before);
    let near = |q: P2, l: &AreaLine| segments(&l.curve).iter().any(|(c, d)| geom::dist_to_segment(q, *c, *d) <= TOL);
    let went = |id: Id| {
        let (Some(Element::Area(old)), Some(Element::Area(a))) = (before.elements.get(id), m.elements.get(id)) else { return None };
        if old != a {
            return None;
        }
        let there: Vec<(Id, &AreaLine)> = lines(before, old.level, old.set(before)?).collect();
        let ring = all.bound(id, old).ok()?.outer;
        let mut round: Vec<Guid> = Vec::new();
        // How a drawn side went: one wall alone looks the same turned half round and mirrored, its whole building doesn't.
        let mut house: Option<Went> = None;
        for (p, q) in ring.iter().zip(ring.iter().cycle().skip(1)) {
            let middle = (*p + *q) * 0.5;
            let on = || there.iter().filter(|(_, l)| near(middle, l));
            match on().find_map(|(_, l)| l.picked) {
                Some(p) if round.contains(&p.wall) => {}
                Some(p) => round.push(p.wall),
                None => match on().find_map(|(id, _)| drawn.iter().find(|d| d.id == *id)) {
                    Some(d) => house = Some(d.went),
                    // A joint across a step between two walls' faces.
                    None if p.dist(*q) <= MAX_STEP => {}
                    None => return None,
                },
            }
        }
        let walls: Vec<_> = round.iter().map(|w| Some((before.wall(*w)?, m.wall(*w)?))).collect::<Option<_>>()?;
        let went = house.filter(|h| walls.iter().all(|(a, b)| h.takes(a, b))).or_else(|| one_motion(&walls))?;
        let point = geom::micron(went.at(old.point));
        (point.is_finite() && point.dist(old.point) > TOL).then(|| (id, point, old.label.map(|l| geom::micron(went.at(l)))))
    };
    m.lookup().rare("area").filter_map(went).collect()
}

/// How far along its wall now each end of area line `t` is: as far from the end of the wall it was near as it was, or as far along.
fn stretch(m: &Model, before: &Model, t: &Tied) -> Option<(f64, f64)> {
    let (w0, w1) = (before.wall(t.was.wall)?, m.wall(t.now.wall)?);
    let (old, new) = (Axis::of(w0), Axis::of(w1));
    let (long0, long1) = (old.length(), new.length());
    let straight = old.centre().is_none() && new.centre().is_none();
    let back = turned(w0, w1);
    let reach = 2.0 * m.thickness(w1).abs().max(before.thickness(w0).abs()) + TOL;
    let place = |q: P2| {
        let s = if straight { (q - w0.start).dot((w0.end - w0.start).unit()) } else { old.project(q).0 };
        let s = if back { long0 - s } else { s };
        if (long1 - long0).abs() <= TOL || s <= reach {
            s
        } else if long0 - s <= reach {
            long1 - (long0 - s)
        } else if straight {
            // The wall was cut or run on at an end: the rest of it is where it was.
            (q - w1.start).dot((w1.end - w1.start).unit())
        } else {
            s
        }
    };
    let (a, b) = (place(t.line.curve.start()), place(t.line.curve.end()));
    (a.is_finite() && b.is_finite()).then_some((a, b))
}

/// Whether the wall of `t` points another way than it did, as when a neighbour moved one end of it: how far its face's line runs
/// at its ends is then not what it was.
fn leans(m: &Model, before: &Model, t: &Tied) -> Option<bool> {
    let way = |w: &crate::model::Wall| (w.end - w.start).unit();
    Some(way(before.wall(t.was.wall)?).cross(way(m.wall(t.now.wall)?)).abs() > 1e-9)
}

/// Area line `t` where its wall is now: its face's whole line where it was that, else the same stretch of the wall.
fn carried(m: &Model, before: &Model, t: &Tied) -> Option<Taken> {
    let id = m.elements.id(t.now.wall)?;
    let whole = from_wall(m, id, t.now.face, t.now.offset)?;
    let was = walls::face_line(before, before.elements.id(t.was.wall)?, t.was.face, t.was.offset)?;
    if same_line(&was, &t.line.curve) {
        return Some(whole);
    }
    let w = m.wall(t.now.wall)?;
    let (axis, off) = (Axis::of(w), line_off(m, w, t.now.face, t.now.offset));
    let (mut a, mut b) = stretch(m, before, t)?;
    if leans(m, before, t)? && axis.centre().is_none() {
        // An end by the wall's own is where that is now, and runs on from there as a line taken afresh does.
        let reach = 2.0 * m.thickness(w).abs() + TOL;
        for end in [whole.curve.start(), whole.curve.end()].map(|q| (q - w.start).dot((w.end - w.start).unit())) {
            for s in [&mut a, &mut b] {
                if (*s - end).abs() <= reach {
                    *s = end;
                }
            }
        }
    }
    if (a - b).abs() <= TOL {
        return None;
    }
    let (from, to) = (geom::micron(axis.at(a, off)), geom::micron(axis.at(b, off)));
    let curve = if axis.centre().is_some() { Curve::arc_through(from, to, axis.at((a + b) / 2.0, off)) } else { Curve::line(from, to) };
    Some(Taken { curve, picked: Some(t.now) })
}
