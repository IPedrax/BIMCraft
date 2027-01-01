//! A line pattern made from lines drawn in a view, as a fill pattern is made of them (`fills/make.rs`): the detail lines
//! picked, laid along the line from one point to another, are the dashes and dots of one repeat of the pattern, and the
//! stretches between them its spaces.
//!
//! Each piece is read along that line (what it covers of it, between 0 and the repeat's length): pieces that overlap are
//! one dash, a piece too short to draw as a dash on paper is a dot at its middle, and what lies beyond the repeat is cut
//! off. The pattern starts with its first dash or dot, the space before it going at the end, so it repeats the same.
//! Lengths are the drawing's on paper, at the view's scale, as a line pattern's always are.

use crate::geom::P2;
use crate::ids::Guid;
use crate::lines::{LinePattern, MAX_SEGMENTS, MIN_SEGMENT, Segment};
use crate::model::{Element, Id, Model};

/// The most points the lines picked may have between them, ends and the points of their curves.
pub const MAX_POINTS: usize = 20_000;

/// A piece shorter than this on paper, mm, is a dot: a dash that short is one anyway.
pub const DOT_BELOW: f64 = 0.25;

/// How far off the line a piece may lie, as a share of the repeat: a line drawn by hand a little off it still counts.
const OFF: f64 = 0.02;

/// The pattern the straight pieces `segments` make along the line from `a` to `b`, one repeat of it, its lengths on
/// paper at 1 : `scale`. An error says what to fix: a repeat too short, a piece off the line, nothing on it, no gap in it.
pub fn from_segments(segments: &[[P2; 2]], a: P2, b: P2, scale: f64) -> Result<LinePattern, String> {
    if !(a.is_finite() && b.is_finite() && scale.is_finite() && scale > 0.0) {
        return Err("the ends of the repeat are points".into());
    }
    let length = a.dist(b);
    let paper = |l: f64| l / scale;
    if paper(length) < 2.0 * MIN_SEGMENT {
        return Err(format!("the repeat is {:.3} mm on paper; it is at least {} mm", paper(length), 2.0 * MIN_SEGMENT));
    }
    let u = (b - a) * (1.0 / length);
    let off = OFF * length;
    let mut spans: Vec<(f64, f64)> = Vec::new();
    for s in segments {
        if !(s[0].is_finite() && s[1].is_finite()) {
            continue;
        }
        let (p, q) = (s[0] - a, s[1] - a);
        let away = u.cross(p).abs().max(u.cross(q).abs());
        if away > off {
            return Err(format!(
                "a line lies {away:.1} mm off the line from the start of the repeat to its end; a line pattern's dashes lie along it"
            ));
        }
        let (t0, t1) = (u.dot(p).clamp(0.0, length), u.dot(q).clamp(0.0, length));
        spans.push((t0.min(t1), t0.max(t1)));
    }
    spans.sort_by(|x, y| x.0.total_cmp(&y.0));
    // Pieces that overlap or touch are one dash.
    let mut merged: Vec<(f64, f64)> = Vec::new();
    for (lo, hi) in spans {
        match merged.last_mut() {
            Some(last) if lo <= last.1 + 1e-9 * length => last.1 = last.1.max(hi),
            _ => merged.push((lo, hi)),
        }
    }
    let Some(&(first, _)) = merged.first() else {
        return Err("no line lies along the repeat: pick lines drawn on the line from its start to its end".into());
    };
    if merged.len() == 1 && merged[0].1 - merged[0].0 >= length - 1e-9 * length {
        return Err("the lines cover the whole repeat, which is a solid line: leave gaps between the dashes".into());
    }
    let dot = |(lo, hi): (f64, f64)| paper(hi - lo) < DOT_BELOW;
    // Each piece where it starts along the repeat, from the first one's start: a dot at its middle.
    let start = if dot(merged[0]) { (merged[0].0 + merged[0].1) / 2.0 } else { first };
    let mut out: Vec<Segment> = Vec::new();
    let mut at = start;
    for &(lo, hi) in &merged {
        if dot((lo, hi)) {
            let middle = (lo + hi) / 2.0;
            push_space(&mut out, paper(middle - at));
            out.push(Segment::Dot);
            at = middle + Segment::Dot.length() * scale;
        } else {
            push_space(&mut out, paper(lo - at));
            out.push(Segment::Dash(paper(hi - lo)));
            at = hi;
        }
    }
    // Round to the first piece again: the space after the last and before the first.
    push_space(&mut out, paper(length - at + start));
    if out.len() > MAX_SEGMENTS {
        return Err(format!("the lines make {} dashes, dots and spaces; a pattern has at most {MAX_SEGMENTS}", out.len()));
    }
    let pattern = LinePattern(out);
    pattern.check("made").map_err(|e| e.replace("line pattern `made`", "the pattern"))?;
    Ok(pattern)
}

/// A space of `l` mm after what `out` holds: none when there's no room between, joined to a space before it.
fn push_space(out: &mut Vec<Segment>, l: f64) {
    if l <= 1e-9 {
        return;
    }
    match out.last_mut() {
        Some(Segment::Space(s)) => *s += l,
        _ => out.push(Segment::Space(l)),
    }
}

/// The pattern detail lines `ids`, all of one view, make along the line from `a` to `b` (in the view's terms), on paper
/// at the view's scale.
pub fn from_lines(m: &Model, ids: &[Id], a: P2, b: P2) -> Result<LinePattern, String> {
    let (segments, scale) = pieces(m, ids)?;
    from_segments(&segments, a, b, scale)
}

/// The pattern detail lines `ids` make when no repeat is given, as the desktop's From Drawn Lines asks: the repeat runs from
/// one end of what is drawn to the other, along the line between them, and closes with a space as long as the mean of the
/// gaps drawn (half the dash, where there is only one). It is a draft to adjust.
pub fn from_drawn(m: &Model, ids: &[Id]) -> Result<LinePattern, String> {
    let (segments, scale) = pieces(m, ids)?;
    let (a, b) = repeat_of(&segments)?;
    from_segments(&segments, a, b, scale)
}

/// The ends of the repeat `segments` make by themselves: see [`from_drawn`].
fn repeat_of(segments: &[[P2; 2]]) -> Result<(P2, P2), String> {
    let points = || segments.iter().flatten().copied().filter(|p| p.is_finite());
    let farthest = |from: P2| points().max_by(|x, y| from.dist(*x).total_cmp(&from.dist(*y)));
    let ends = points().next().and_then(farthest).and_then(|one| farthest(one).map(|other| (one, other)));
    let Some((mut a, mut b)) = ends else { return Err("pick the detail lines the pattern is made of".into()) };
    // Read left to right, bottom to top, whichever way the lines were drawn.
    if (b.0, b.1) < (a.0, a.1) {
        std::mem::swap(&mut a, &mut b);
    }
    let length = a.dist(b);
    if !(length.is_finite() && length > 0.0) {
        return Err("the lines picked have no length".into());
    }
    let u = (b - a) * (1.0 / length);
    let mut spans: Vec<(f64, f64)> = segments
        .iter()
        .map(|s| {
            let (p, q) = (u.dot(s[0] - a), u.dot(s[1] - a));
            (p.min(q), p.max(q))
        })
        .collect();
    spans.sort_by(|x, y| x.0.total_cmp(&y.0));
    let (mut end, mut gaps, mut count) = (0.0f64, 0.0, 0usize);
    for (lo, hi) in spans {
        if lo - end > 1e-9 * length {
            gaps += lo - end;
            count += 1;
        }
        end = end.max(hi);
    }
    let gap = if count == 0 { length / 2.0 } else { gaps / count as f64 };
    Ok((a, b + u * gap))
}

/// The straight pieces of detail lines `ids`, all of one view, and that view's scale.
fn pieces(m: &Model, ids: &[Id]) -> Result<(Vec<[P2; 2]>, f64), String> {
    let mut view: Option<Guid> = None;
    let mut segments = Vec::new();
    let mut points = 0usize;
    for &id in ids {
        let Some(e) = m.elements.get(id) else { return Err(format!("no element {id}")) };
        let Element::DetailLine(l) = e else {
            return Err(format!("{} {id} is not a detail line; a pattern is made of detail lines", e.category()));
        };
        if view.is_some_and(|v| v != l.view) {
            return Err("the lines are in different views; a pattern's lines are all in one".into());
        }
        view = Some(l.view);
        let pts = l.drawn(m);
        points = points.saturating_add(pts.len());
        if points > MAX_POINTS {
            return Err(format!("the lines have more than {MAX_POINTS} points between them"));
        }
        segments.extend(pts.windows(2).map(|w| [w[0], w[1]]));
    }
    let Some(view) = view else { return Err("pick the detail lines the pattern is made of".into()) };
    let scale = match m.elements.get(view) {
        Some(Element::Sheet(_)) => 1.0,
        _ => crate::graphics::scale_of(m, view),
    };
    let scale = if scale.is_finite() && scale > 0.0 { scale } else { 1.0 };
    Ok((segments, scale))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lengths(p: &LinePattern) -> Vec<String> {
        p.0.iter()
            .map(|s| match s {
                Segment::Dash(l) => format!("dash {l:.3}"),
                Segment::Space(l) => format!("space {l:.3}"),
                Segment::Dot => "dot".into(),
                other => format!("{other:?}"),
            })
            .collect()
    }

    fn repeat(p: &LinePattern) -> f64 {
        p.0.iter().map(Segment::length).sum()
    }

    #[test]
    fn a_dash_and_a_dot_drawn_at_one_to_a_hundred_are_a_dash_dot_pattern_on_paper() {
        // 6 m of dash, then a dot 3 m on, in a 12 m repeat: 6 mm, 3 mm, a dot, and the rest, on paper.
        let lines = [[P2(0.0, 0.0), P2(600.0, 0.0)], [P2(900.0, 0.0), P2(902.0, 0.0)]];
        let p = from_segments(&lines, P2(0.0, 0.0), P2(1200.0, 0.0), 100.0).unwrap();
        assert_eq!(lengths(&p), ["dash 6.000", "space 3.010", "dot", "space 2.980"]);
        assert!((repeat(&p) - 12.0).abs() < 1e-9, "{}", repeat(&p));
    }

    #[test]
    fn pieces_overlapping_are_one_dash_what_lies_beyond_is_cut_and_the_pattern_starts_with_a_dash() {
        // Drawn from the middle of a gap, slanted, with two pieces overlapping and one running past the end.
        let (a, b) = (P2(0.0, 0.0), P2(300.0, 400.0));
        let at = |t: f64| P2(0.6 * t, 0.8 * t);
        let lines = [[at(100.0), at(250.0)], [at(200.0), at(300.0)], [at(400.0), at(600.0)]];
        let p = from_segments(&lines, a, b, 50.0).unwrap();
        assert_eq!(lengths(&p), ["dash 4.000", "space 2.000", "dash 2.000", "space 2.000"]);
        assert!((repeat(&p) - 10.0).abs() < 1e-9);
    }

    #[test]
    fn with_no_repeat_given_it_closes_with_the_mean_gap_drawn() {
        let lines = [[P2(1500.0, 0.0), P2(1200.0, 0.0)], [P2(0.0, 0.0), P2(800.0, 0.0)]];
        let (a, b) = repeat_of(&lines).unwrap();
        assert_eq!((a, b), (P2(0.0, 0.0), P2(1900.0, 0.0)));
        // One dash alone is followed by a space half as long.
        assert_eq!(repeat_of(&[[P2(0.0, 0.0), P2(0.0, 600.0)]]).unwrap(), (P2(0.0, 0.0), P2(0.0, 900.0)));
        assert!(repeat_of(&[]).is_err());
        assert!(repeat_of(&[[P2(1.0, 1.0), P2(1.0, 1.0)]]).unwrap_err().contains("no length"));
    }

    #[test]
    fn what_cant_be_a_line_pattern_says_why() {
        let (a, b) = (P2(0.0, 0.0), P2(1000.0, 0.0));
        let cases: [(&[[P2; 2]], &str); 3] = [
            (&[[P2(0.0, 0.0), P2(500.0, 300.0)]], "off the line"),
            (&[[P2(0.0, 500.0), P2(500.0, 500.0)]], "off the line"),
            (&[[P2(-10.0, 0.0), P2(1010.0, 0.0)]], "solid line"),
        ];
        for (lines, why) in cases {
            let e = from_segments(lines, a, b, 100.0).unwrap_err();
            assert!(e.contains(why), "{e}");
        }
        assert!(from_segments(&[], a, b, 100.0).unwrap_err().contains("no line"));
        assert!(from_segments(&[[a, b]], a, P2(5.0, 0.0), 100.0).unwrap_err().contains("at least"));
        let many: Vec<[P2; 2]> = (0..40).map(|k| [P2(k as f64 * 25.0, 0.0), P2(k as f64 * 25.0 + 10.0, 0.0)]).collect();
        assert!(from_segments(&many, a, b, 1.0).unwrap_err().contains("at most"));
    }
}
