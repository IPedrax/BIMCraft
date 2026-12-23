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
}

/// A line that was on its wall and that the command left alone, with what it was taken from before and now.
struct Tied {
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

/// What the lines of walls the command turned round are on now: the same side of the building, the wall's other face.
pub(crate) fn turned_ties(m: &Model, before: &Model) -> Vec<(Id, Picked)> {
    if m.lookup().rare("arealine").next().is_none() || !walls_changed(m, before) {
        return Vec::new();
    }
    let tie = |id: Id| {
        let (Some(Element::AreaLine(l)), Some(Element::AreaLine(old))) = (m.elements.get(id), before.elements.get(id)) else { return None };
        let p = l.picked.filter(|_| l == old)?;
        turned(before.wall(p.wall)?, m.wall(p.wall)?).then(|| {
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
        groups.entry((l.level, l.set.clone())).or_default().push(Tied { line: l.clone(), was, now });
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
        let mut again = Again { level, set, outline: Vec::new(), carried: Vec::new() };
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
        let own = |t: &&Tied| !again.outline.iter().any(|o| o.picked.is_some_and(|p| p.wall == t.now.wall && p.face == t.now.face));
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
    retake(m, level, set, taken, true).new.is_empty().then_some(walls)
}

/// Area line `t` where its wall is now: its face's whole line where it was that, else the same stretch of the wall. An end near
/// one of the wall's own keeps as far from it.
fn carried(m: &Model, before: &Model, t: &Tied) -> Option<Taken> {
    let whole = from_wall(m, m.elements.id(t.now.wall)?, t.now.face, t.now.offset)?;
    let was = walls::face_line(before, before.elements.id(t.was.wall)?, t.was.face, t.was.offset)?;
    if same_line(&was, &t.line.curve) {
        return Some(whole);
    }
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
            (q - w1.start).dot((w1.end - w1.start).unit())
        } else {
            s
        }
    };
    let off = line_off(m, w1, t.now.face, t.now.offset);
    let (a, b) = (place(t.line.curve.start()), place(t.line.curve.end()));
    if !(a.is_finite() && b.is_finite()) || (a - b).abs() <= TOL {
        return None;
    }
    let (from, to) = (geom::micron(new.at(a, off)), geom::micron(new.at(b, off)));
    let curve = if new.centre().is_some() { Curve::arc_through(from, to, new.at((a + b) / 2.0, off)) } else { Curve::line(from, to) };
    Some(Taken { curve, picked: Some(t.now) })
}
