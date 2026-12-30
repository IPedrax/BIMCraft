//! F7a: a family's dimensions in its plans and elevations, as Revit's family editor has them. Aligned Dimension (DI) picks
//! reference planes and extrusion ends one after another and a click on nothing places the string; a dimension selected shows
//! a padlock under each segment and, with two or more, the EQ toggle over it, and the Options Bar's Label gives it a length
//! parameter (or Create Parameter…). Align (AL) moves what is picked second onto what is picked first and leaves a padlock,
//! which locks them. Flexing a type solves them (`bimcraft_core::family::constraints`); what can't hold says "Constraints are
//! not satisfied", with Remove Constraints or Cancel; a label, lock or EQ that adds nothing to the others is refused as
//! over-constrained. The marks are the core's (`constraints::marks`), painted over the view's picture. Angular Dimension
//! (F7c) picks lines that cross (reference lines, plane traces, lines of forms) and a click on nothing places its arc; its
//! label is an Angle parameter.
use super::select_box::Picked;
use super::views::{PICKED, Views};
use super::*;
pub(super) use bimcraft_core::family::constraints::DimMark;
use bimcraft_core::family::constraints::{self, Edit, NOT_SATISFIED, Unsat};
use bimcraft_core::family::views::{Staged, Which};
use bimcraft_core::family::{DimKind, DimRef, DimView, FamilyDimension, Spot, Val};
use bimcraft_core::geom::P2;
use bimcraft_core::ids::Guid;
use bimcraft_core::model::Lock;
use bimcraft_core::render::View;
use bimcraft_core::units::Units;
use egui::{Painter, Pos2, Vec2};

/// What T19 says of a label, lock or EQ that adds nothing to the constraints there are.
pub(crate) const OVER: &str = msg!("The dimension is over-constrained");
/// The Options Bar's label for no label, and its entry for a new parameter.
const NONE: &str = msg!("<None>");
const CREATE: &str = msg!("Create Parameter…");
/// Revit's title for what can't hold (the core says it in the same words, `NOT_SATISFIED`).
const UNSATISFIED: &str = msg!("Constraints are not satisfied");

/// How near a click must be to what it picks, in pixels.
const NEAR: f32 = 7.0;

/// "Constraints are not satisfied": why, the dimensions in it (by GUID), and what was being done, which Remove Constraints
/// does again once they are taken off.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Unsatisfied {
    pub(crate) message: String,
    pub(crate) dims: Vec<Guid>,
    pub(crate) retry: Retry,
}

/// What was being done when the constraints couldn't hold.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Retry {
    /// A plane dragged to an offset along its normal.
    Drag(Guid, f64),
    /// Align, of the second reference onto the first.
    Align(DimRef, DimRef),
    /// Family Types' Apply (or OK, which closes it).
    Types { ok: bool },
    /// A rotation, a mirror or a scale.
    Modify(super::modify::Again),
}

/// Create Parameter…, for the selected dimension's label, or a selected nested instance's (T24, `nested`: the instance and
/// its family's category, which the new family type parameter picks among): the Parameter Properties a label needs.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Creating {
    dim: Guid,
    pub(super) nested: Option<(usize, Category)>,
    name: String,
    instance: bool,
    reporting: bool,
    error: Option<String>,
}

impl Creating {
    /// Create Parameter… for nested instance `i`'s Label (T24): a family type of `of`, its family's category.
    pub(crate) fn for_label(i: usize, of: Category) -> Creating {
        Creating { nested: Some((i, of)), ..Creating::default() }
    }
}

/// What a click on the dimensions asked, done once the view is drawn.
pub(super) enum Clicked {
    Select(Guid),
    Lock(Guid, usize),
    Equal(Guid),
    Unlock(Guid),
    AlignLock,
}

/// An arc's start angle and its sweep, on screen (radians).
type Sweep = (f32, f32);

/// An angular dimension's arc on screen: where its lines cross, its radius in pixels, and each segment's start angle and
/// sweep (screen radians, y down), the short way round.
fn arcs(m: &DimMark, screen: &dyn Fn(P2) -> Pos2) -> Option<(Pos2, f32, Vec<Sweep>)> {
    let v = screen(*m.points.first()?);
    let rays: Vec<Pos2> = m.points.iter().skip(1).map(|p| screen(*p)).collect();
    let r = (*rays.first()? - v).length();
    if !(r > 1.0 && r.is_finite()) {
        return None;
    }
    let angle = |p: Pos2| (p.y - v.y).atan2(p.x - v.x);
    let tau = std::f32::consts::TAU;
    let segs = rays
        .windows(2)
        .map(|w| {
            let (a, b) = (angle(w[0]), angle(w[1]));
            let mut sweep = (b - a).rem_euclid(tau);
            if sweep > std::f32::consts::PI {
                sweep -= tau;
            }
            (a, sweep)
        })
        .collect();
    Some((v, r, segs))
}

/// The point at `angle` (screen radians), `r` pixels from `v`.
fn polar(v: Pos2, r: f32, angle: f32) -> Pos2 {
    v + vec2(angle.cos(), angle.sin()) * r
}

/// What an angle reads: degrees, to two places at most.
fn degrees(a: f64) -> String {
    let s = format!("{a:.2}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    format!("{s}°")
}

/// Where a selected dimension's segment's padlock and its EQ toggle are, on screen.
fn lock_at(m: &DimMark, i: usize, screen: &dyn Fn(P2) -> Pos2) -> Option<Pos2> {
    // An angle's: inside its arc, on its middle, clear of the lines either side.
    if m.kind == DimKind::Angular {
        let (v, r, segs) = arcs(m, screen)?;
        let (a, sweep) = *segs.get(i)?;
        return Some(polar(v, (r - 20.0).max(r * 0.55), a + sweep / 2.0));
    }
    let (a, b) = (screen(*m.points.get(i)?), screen(*m.points.get(i + 1)?));
    // A radius's or a diameter's: beside its leader past the circle, clear of it.
    if m.kind != DimKind::Aligned {
        let along = (b - a).normalized();
        return along.is_finite().then(|| b + along * 9.0 + down(a, b) * 12.0);
    }
    Some(a + (b - a) * 0.5 + down(a, b) * 16.0)
}

fn equal_at(m: &DimMark, screen: &dyn Fn(P2) -> Pos2) -> Option<Pos2> {
    // An angular string's: past its first end, on round its arc.
    if m.kind == DimKind::Angular {
        let (v, r, segs) = arcs(m, screen)?;
        let (a, sweep) = *segs.first()?;
        let back = (22.0 + 16.0) / r;
        return Some(polar(v, r, a - back * sweep.signum()));
    }
    let (a, b) = (screen(*m.points.first()?), screen(*m.points.last()?));
    Some(a + (b - a) * 0.5 - down(a, b) * 30.0)
}

/// The room a padlock centred at `c` takes on screen, shut or open (its shackle lifted), with a hair round it.
pub(crate) fn lock_rect(c: Pos2) -> Rect {
    Rect::from_min_max(pos2(c.x - 7.0, c.y - 12.0), pos2(c.x + 7.0, c.y + 8.0))
}

/// Whether the segment from `a` to `b` passes through `r` (Liang-Barsky).
pub(crate) fn crosses(a: Pos2, b: Pos2, r: Rect) -> bool {
    let d = b - a;
    let (mut t0, mut t1) = (0.0f32, 1.0f32);
    for (p, q) in [(-d.x, a.x - r.min.x), (d.x, r.max.x - a.x), (-d.y, a.y - r.min.y), (d.y, r.max.y - a.y)] {
        if p == 0.0 {
            if q < 0.0 {
                return false;
            }
        } else {
            let t = q / p;
            if p < 0.0 {
                t0 = t0.max(t);
            } else {
                t1 = t1.min(t);
            }
            if t0 > t1 {
                return false;
            }
        }
    }
    true
}

/// Where an Align padlock goes on screen: beside the aligned line through `base` (running along `dir`), a few pixels off it
/// to its outer side (away from what `inside` says is a form's inside, where one is), slid along the line as little as
/// takes it clear of every line of `lines`, of the padlocks `taken` and of the inside; on the other side only where the
/// outer one has no room. So a padlock never covers a line, the one it locks among them, or another padlock, and a plane's
/// through a form is slid out past the form's outline, where it can be clicked.
pub(super) fn padlock_spot(base: Pos2, dir: Vec2, inside: &dyn Fn(Pos2) -> bool, lines: &[[Pos2; 2]], taken: &[Pos2]) -> Pos2 {
    let dir = if dir.is_finite() && dir.length_sq() > 0.0 { dir.normalized() } else { vec2(1.0, 0.0) };
    let n = vec2(-dir.y, dir.x);
    let out = if inside(base + n * 6.0) && !inside(base - n * 6.0) { -n } else { n };
    let free = |c: Pos2| {
        let r = lock_rect(c);
        !lines.iter().any(|[a, b]| crosses(*a, *b, r)) && taken.iter().all(|t| !lock_rect(*t).intersects(r))
    };
    let spot = |side: Vec2, k: usize| {
        // Off the line by half the padlock's width along `side` and a gap, whatever way the line runs.
        let off = 4.0 + 7.0 * side.x.abs() + 12.0 * side.y.abs();
        let slide = if k.is_multiple_of(2) { (k / 2) as f32 } else { -((k / 2 + 1) as f32) } * 14.0;
        base + side * off + dir * slide
    };
    // Outside every form first, near, then slid further (a plane through a box: past its outline); then anywhere clear.
    for (reach, outside) in [(13, true), (61, true), (13, false)] {
        for side in [out, -out] {
            for k in 0..reach {
                let c = spot(side, k);
                if free(c) && (!outside || !inside(c)) {
                    return c;
                }
            }
        }
    }
    spot(out, 0)
}

/// Whether `p` is inside the closed ring `ring` (even-odd).
pub(super) fn within(ring: &[Pos2], p: Pos2) -> bool {
    let mut inside = false;
    for k in 0..ring.len() {
        let (a, b) = (ring[k], ring[(k + 1) % ring.len()]);
        if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x) {
            inside = !inside;
        }
    }
    inside
}

/// Square to the line from `a` to `b` on screen, toward the bottom of the page (to the right for an upright one).
fn down(a: Pos2, b: Pos2) -> Vec2 {
    let d = (b - a).normalized();
    let n = vec2(-d.y, d.x);
    if n.y < -1e-6 || (n.y.abs() <= 1e-6 && n.x < 0.0) { -n } else { n }
}

/// How far `p` is from the segment `a`–`b`.
fn off(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let t = if ab.length_sq() > 0.0 { ((p - a).dot(ab) / ab.length_sq()).clamp(0.0, 1.0) } else { 0.0 };
    (a + ab * t - p).length()
}

/// The ink dimensions are drawn in over the view's paper.
fn ink() -> Color32 {
    if crate::style::canvas_dark() { Color32::from_gray(225) } else { Color32::from_gray(30) }
}

/// The view's paper, which a dimension's text is set on.
fn paper() -> Color32 {
    crate::canvas::color(bimcraft_core::render::PAPER)
}

/// A padlock at `c`: shut, or open (its shackle lifted to one side).
pub(super) fn padlock(painter: &Painter, c: Pos2, locked: bool, color: Color32) {
    let body = Rect::from_center_size(c + vec2(0.0, 2.5), vec2(10.0, 7.5));
    painter.rect_filled(body, 1.5, color);
    let lift = if locked { 0.0 } else { 3.0 };
    let (l, r) = (body.left() + 2.5, body.right() - 2.5);
    let top = body.top() - 4.5 - lift;
    let pts: Vec<Pos2> = (0..=8)
        .map(|k| {
            let a = std::f32::consts::PI * k as f32 / 8.0;
            pos2((l + r) / 2.0 - a.cos() * (r - l) / 2.0, top - a.sin() * 2.0 + 2.0)
        })
        .collect();
    let mut shackle = vec![pos2(l, body.top() - if locked { 0.0 } else { lift + 1.0 })];
    shackle.extend(pts);
    shackle.push(pos2(r, body.top()));
    painter.add(egui::Shape::line(shackle, Stroke::new(1.6, color)));
}

/// Dimension mark `m` painted: its line, a tick and a short witness at each reference, each segment's length (EQ, or its
/// label and length) over it; selected, a padlock under each segment and the EQ toggle over a string. An Align lock is its
/// padlock alone, shut.
pub(super) fn paint(painter: &Painter, m: &DimMark, screen: &dyn Fn(P2) -> Pos2, selected: bool, units: Units, lock: Option<Pos2>) {
    let color = if selected { PICKED } else { ink() };
    if m.alignment {
        if let Some(at) = lock {
            padlock(painter, at, true, if selected { PICKED } else { pal().accent });
        }
        return;
    }
    if m.kind == DimKind::Angular {
        paint_angular(painter, m, screen, selected, color);
        return;
    }
    if m.kind != DimKind::Aligned {
        paint_radial(painter, m, screen, selected, units, color);
        return;
    }
    let pts: Vec<Pos2> = m.points.iter().map(|p| screen(*p)).collect();
    let (Some(&first), Some(&last)) = (pts.first(), pts.last()) else { return };
    let along = (last - first).normalized();
    let along = if along.is_finite() && along.length_sq() > 0.0 { along } else { vec2(1.0, 0.0) };
    let n = vec2(-along.y, along.x);
    let stroke = Stroke::new(1.0, color);
    painter.line_segment([first - along * 8.0, last + along * 8.0], stroke);
    for p in &pts {
        painter.line_segment([*p - n * 9.0, *p + n * 9.0], stroke);
        painter.line_segment([*p - (along + n) * 4.0, *p + (along + n) * 4.0], Stroke::new(1.6, color));
    }
    let up = -down(first, last);
    let angle = {
        let a = along.y.atan2(along.x);
        // Read from below or from the right, as a drawing's dimensions are: up the page, never down it.
        if a > std::f32::consts::FRAC_PI_2 - 1e-3 {
            a - std::f32::consts::PI
        } else if a < -std::f32::consts::FRAC_PI_2 - 1e-3 {
            a + std::f32::consts::PI
        } else {
            a
        }
    };
    let font = egui::FontId::proportional(12.0);
    for (i, w) in pts.windows(2).enumerate() {
        let len = m.lengths.get(i).copied().unwrap_or(0.0);
        let text = match &m.label {
            _ if m.equal && m.lengths.len() > 1 => t("EQ").to_string(),
            Some(l) => format!("{l} = {}", units.length(len)),
            None => units.length(len),
        };
        let galley = painter.layout_no_wrap(text, font.clone(), color);
        let mid = w[0] + (w[1] - w[0]) * 0.5 + up * 9.0;
        let size = galley.size();
        // Centred on `mid`, turned with the line.
        let (s, c) = angle.sin_cos();
        let half = vec2(size.x / 2.0, size.y);
        let corner = mid - vec2(half.x * c - half.y * s, half.x * s + half.y * c);
        // On the paper, so a line under it (a plane's trace through its middle) doesn't cross it out.
        let turned = |x: f32, y: f32| corner + vec2(x * c - y * s, x * s + y * c);
        let pad = 2.0;
        let ring = vec![turned(-pad, 0.0), turned(size.x + pad, 0.0), turned(size.x + pad, size.y), turned(-pad, size.y)];
        painter.add(egui::Shape::convex_polygon(ring, paper(), Stroke::NONE));
        painter.add(egui::epaint::TextShape::new(corner, galley, color).with_angle(angle));
        if selected && let Some(at) = lock_at(m, i, screen) {
            let locked = m.locked.get(i).copied().unwrap_or(false);
            padlock(painter, at, locked, if locked { pal().accent } else { pal().muted });
        }
    }
    if selected
        && pts.len() > 2
        && let Some(at) = equal_at(m, screen)
    {
        let tone = if m.equal { pal().accent } else { pal().muted };
        let r = Rect::from_center_size(at, vec2(22.0, 14.0));
        painter.rect_stroke(r, 2.0, Stroke::new(1.0, tone), StrokeKind::Inside);
        painter.text(at, egui::Align2::CENTER_CENTER, "EQ", egui::FontId::proportional(10.0), tone);
        if !m.equal {
            painter.line_segment([r.left_bottom(), r.right_top()], Stroke::new(1.0, tone));
        }
    }
}

/// A radial or diameter dimension's mark painted (F7b): its line from the centre (or across the circle), an arrow where it
/// meets the circle, and `R` or `⌀` and its length (or its label and length) over it, read up the page; selected, its
/// padlock under it.
fn paint_radial(painter: &Painter, m: &DimMark, screen: &dyn Fn(P2) -> Pos2, selected: bool, units: Units, color: Color32) {
    let (Some(a), Some(b)) = (m.points.first().map(|p| screen(*p)), m.points.last().map(|p| screen(*p))) else { return };
    let along = (b - a).normalized();
    if !along.is_finite() || along.length_sq() == 0.0 {
        return;
    }
    let stroke = Stroke::new(1.0, color);
    let n = vec2(-along.y, along.x);
    // The leader runs on past the circle to where its text is, clear of the circle.
    let end = b + along * 18.0;
    painter.line_segment([a, end], stroke);
    let arrow = |tip: Pos2, way: Vec2| {
        painter.add(egui::Shape::convex_polygon(vec![tip, tip - way * 9.0 + n * 3.0, tip - way * 9.0 - n * 3.0], color, Stroke::NONE));
    };
    arrow(b, along);
    if m.kind == DimKind::Diameter {
        arrow(a, -along);
    } else {
        painter.circle_filled(a, 2.0, color);
    }
    let len = m.lengths.first().copied().unwrap_or(0.0);
    let sign = if m.kind == DimKind::Diameter { "⌀" } else { "R" };
    let text = match &m.label {
        Some(l) => format!("{l} = {}", units.length(len)),
        None => format!("{sign} {}", units.length(len)),
    };
    // Level, read as a note is, beyond the leader's end on its side.
    let (anchor, at) =
        if along.x >= 0.0 { (egui::Align2::LEFT_CENTER, end + vec2(4.0, 0.0)) } else { (egui::Align2::RIGHT_CENTER, end - vec2(4.0, 0.0)) };
    let galley = painter.layout_no_wrap(text, egui::FontId::proportional(12.0), color);
    let r = anchor.anchor_size(at, galley.size());
    painter.rect_filled(r.expand2(vec2(2.0, 0.0)), 0.0, paper());
    painter.galley(r.min, galley, color);
    if selected && let Some(at) = lock_at(m, 0, screen) {
        let locked = m.locked.first().copied().unwrap_or(false);
        padlock(painter, at, locked, if locked { pal().accent } else { pal().muted });
    }
}

/// An angular dimension's mark painted (F7c): an arc between each two of its lines at the radius it was placed at, an arrow
/// at each end of each arc, a short witness along each line where the arc meets it, and each angle (or EQ, or its label and
/// angle) level just outside the middle of its arc; selected, a padlock inside each arc and the EQ toggle past a string's
/// first end.
fn paint_angular(painter: &Painter, m: &DimMark, screen: &dyn Fn(P2) -> Pos2, selected: bool, color: Color32) {
    let Some((v, r, segs)) = arcs(m, screen) else { return };
    let stroke = Stroke::new(1.0, color);
    let font = egui::FontId::proportional(12.0);
    for (i, (a, sweep)) in segs.iter().enumerate() {
        let n = ((sweep.abs() * r / 4.0).ceil() as usize).clamp(2, 256);
        let pts: Vec<Pos2> = (0..=n).map(|k| polar(v, r, a + sweep * k as f32 / n as f32)).collect();
        painter.add(egui::Shape::line(pts, stroke));
        // The arrows, pointing out along the arc at each end.
        let turn = sweep.signum();
        for (at, out) in [(*a, -turn), (a + sweep, turn)] {
            let tip = polar(v, r, at);
            let tangent = vec2(-at.sin(), at.cos()) * out;
            let radial = vec2(at.cos(), at.sin());
            let back = tip - tangent * 9.0;
            painter.add(egui::Shape::convex_polygon(vec![tip, back + radial * 3.0, back - radial * 3.0], color, Stroke::NONE));
        }
        let len = m.lengths.get(i).copied().unwrap_or(0.0);
        let text = match &m.label {
            _ if m.equal && m.lengths.len() > 1 => t("EQ").to_string(),
            Some(l) => format!("{l} = {}", degrees(len)),
            None => degrees(len),
        };
        let galley = painter.layout_no_wrap(text, font.clone(), color);
        let mid = a + sweep / 2.0;
        let dir = vec2(mid.cos(), mid.sin());
        let size = galley.size();
        // Its nearest corner a few pixels off the arc, whichever way the middle points.
        let reach = (dir.x.abs() * size.x + dir.y.abs() * size.y) / 2.0;
        let centre = v + dir * (r + 5.0 + reach);
        painter.galley(centre - size / 2.0, galley, color);
        if selected && let Some(at) = lock_at(m, i, screen) {
            let locked = m.locked.get(i).copied().unwrap_or(false);
            padlock(painter, at, locked, if locked { pal().accent } else { pal().muted });
        }
    }
    // A witness along each line, across the arc.
    for p in m.points.iter().skip(1) {
        let d = (screen(*p) - v).normalized();
        if d.is_finite() {
            painter.line_segment([v + d * (r - 6.0).max(0.0), v + d * (r + 6.0)], stroke);
        }
    }
    if selected
        && segs.len() > 1
        && let Some(at) = equal_at(m, screen)
    {
        let tone = if m.equal { pal().accent } else { pal().muted };
        let rect = Rect::from_center_size(at, vec2(22.0, 14.0));
        painter.rect_stroke(rect, 2.0, Stroke::new(1.0, tone), StrokeKind::Inside);
        painter.text(at, egui::Align2::CENTER_CENTER, "EQ", egui::FontId::proportional(10.0), tone);
        if !m.equal {
            painter.line_segment([rect.left_bottom(), rect.right_top()], Stroke::new(1.0, tone));
        }
    }
}

/// Whether `p` is on angular mark `m`: on one of its arcs, or by an angle's text just outside one.
fn on_arc(m: &DimMark, p: Pos2, screen: &dyn Fn(P2) -> Pos2) -> bool {
    let Some((v, r, segs)) = arcs(m, screen) else { return false };
    let d = p - v;
    let at = d.y.atan2(d.x);
    let tau = std::f32::consts::TAU;
    segs.iter().any(|(a, sweep)| {
        let into = if *sweep >= 0.0 { (at - a).rem_euclid(tau) } else { (a - at).rem_euclid(tau) };
        let near = (d.length() - r).abs() < NEAR || (d.length() > r && d.length() < r + 30.0);
        into <= sweep.abs() + 0.02 && near
    })
}

/// Whether a click selects this dimension by its line, offset text or angular arc.
fn on_dimension(m: &DimMark, p: Pos2, screen: &dyn Fn(P2) -> Pos2) -> bool {
    if m.alignment {
        return false;
    }
    if m.kind == DimKind::Angular {
        return on_arc(m, p, screen);
    }
    let (Some(&first), Some(&last)) = (m.points.first(), m.points.last()) else { return false };
    let (a, b) = (screen(first), screen(last));
    let up = -down(a, b);
    off(p, a, b) < NEAR || off(p, a + up * 9.0, b + up * 9.0) < NEAR
}

/// Selectable dimensions under the pointer, in the same mark order as a click.
pub(super) fn selectable_at(marks: &[DimMark], dims: &[FamilyDimension], p: Pos2, screen: &dyn Fn(P2) -> Pos2) -> Vec<Guid> {
    marks.iter().filter(|m| on_dimension(m, p, screen)).filter_map(|m| dims.get(m.index).map(|d| d.guid)).collect()
}

/// What a click at `p` on the dimensions does, before anything else in the view takes it: a padlock or the EQ toggle of the
/// selected one, an Align lock's padlock, Align's padlock waiting, or a dimension (its line or its text).
pub(super) fn clicked(
    marks: &[DimMark],
    dims: &[FamilyDimension],
    selected: Option<Guid>,
    align_lock: Option<Pos2>,
    locks: &[(usize, Pos2)],
    p: Pos2,
    screen: &dyn Fn(P2) -> Pos2,
) -> Option<Clicked> {
    if align_lock.is_some_and(|at| (at - p).length() < NEAR + 3.0) {
        return Some(Clicked::AlignLock);
    }
    let guid = |m: &DimMark| dims.get(m.index).map(|d| d.guid);
    if let Some(m) = marks.iter().find(|m| guid(m).is_some() && guid(m) == selected) {
        for i in 0..m.lengths.len() {
            if lock_at(m, i, screen).is_some_and(|at| (at - p).length() < NEAR + 1.0) {
                return guid(m).map(|g| Clicked::Lock(g, i));
            }
        }
        let string = if m.kind == DimKind::Angular { m.points.len() > 3 } else { m.points.len() > 2 };
        if string && equal_at(m, screen).is_some_and(|at| (at - p).length() < NEAR + 4.0) {
            return guid(m).map(Clicked::Equal);
        }
    }
    for m in marks.iter().filter(|m| m.alignment) {
        if locks.iter().any(|(i, at)| *i == m.index && lock_rect(*at).contains(p)) {
            return guid(m).map(Clicked::Unlock);
        }
    }
    marks.iter().find(|m| on_dimension(m, p, screen)).and_then(guid).map(Clicked::Select)
}

/// Straight edges of the family symbols shown in plan, using the same geometry the canvas paints.
fn symbol_edges(f: &Family, values: &BTreeMap<String, Val>, which: Which) -> Vec<(DimRef, P2, P2)> {
    use bimcraft_core::family::annotation::{PaperMark, marks_indexed};
    if which != Which::Plan {
        return Vec::new();
    }
    let mut edges = Vec::new();
    let mut marks = marks_indexed(f, values).unwrap_or_default().into_iter().peekable();
    let mut copy = 0;
    while let Some((i, mark)) = marks.next() {
        // marks_indexed draws the copies first, in array order, then the original.
        let item = if marks.peek().is_some_and(|(next, _)| *next == i) {
            copy += 1;
            copy
        } else {
            copy = 0;
            0
        };
        let y = &f.symbols[i];
        if y.guid.is_nil() {
            continue;
        }
        let mut push = |line, i, a: P2, b: P2| {
            if a.dist(b) > 1e-6 {
                edges.push((DimRef::Symbol(y.guid, line, i, item), a, b));
            }
        };
        match mark {
            PaperMark::Line { pts, .. } if !y.line.is_empty() => {
                for (i, pair) in pts.windows(2).enumerate() {
                    push(None, i, pair[0], pair[1]);
                }
            }
            // A region's straight sketch lines, each by its GUID; an arc or a circle is no edge.
            PaperMark::Fill { shape, .. } => {
                for l in shape.lines.iter().filter(|l| !l.guid.is_nil()) {
                    if let bimcraft_core::curves::Curve::Poly { points, arcs, closed: false } = &l.curve
                        && let [a, b] = points[..]
                        && arcs.iter().all(|t| *t == 0.0)
                    {
                        push(Some(l.guid), 0, a, b);
                    }
                }
            }
            _ => {}
        }
    }
    edges
}

/// The references of `flexed` view `which` sees edge on besides its planes, each as the segment it is drawn as (the view's
/// mm): extrusion ends, sketch lines and extrusions' sides (F7b), reference lines' faces.
pub(super) fn traces(flexed: &Family, values: &BTreeMap<String, Val>, st: &Staged, which: Which) -> Vec<(DimRef, P2, P2)> {
    let mut out = constraints::end_faces(flexed, values, st, which);
    out.extend(constraints::sketch_faces(flexed, values, st, which));
    out.extend(constraints::line_faces(flexed, st, which));
    out.extend(symbol_edges(flexed, values, which));
    out
}

/// The points of the ellipses and splines of the sketches view `which` sees flat a dimension or Align takes: their ends, an
/// ellipse's centre and the ends of its axes.
pub(super) fn curve_points(flexed: &Family, values: &BTreeMap<String, Val>, st: &Staged, which: Which) -> Vec<(P2, DimRef)> {
    constraints::sketch_curves(flexed, values, st, which)
        .into_iter()
        .flat_map(|c| c.points.into_iter().map(move |(spot, at)| (at, DimRef::Point(c.form, c.line, spot))))
        .collect()
}

/// The reference under `p` in view `which`: a circle's centre or a point of an ellipse or a spline near it (F7b); else an extrusion's end, a sketch line seen edge
/// on or a reference line's face, or a plane (by the view's drawing), the nearer.
pub(super) fn reference_at(
    flexed: &Family,
    values: &BTreeMap<String, Val>,
    st: &Staged,
    which: Which,
    plane: Option<Guid>,
    p: Pos2,
    screen: &dyn Fn(P2) -> Pos2,
) -> Option<DimRef> {
    let centres = constraints::sketch_circles(flexed, values, st, which).into_iter().filter_map(|c| match c.r {
        DimRef::Sketch(f, l) => Some((c.centre, DimRef::Point(f, l, Spot::Centre))),
        _ => None,
    });
    let point = centres
        .chain(curve_points(flexed, values, st, which))
        .map(|(at, r)| ((screen(at) - p).length(), r))
        .filter(|(d, _)| *d < NEAR)
        .min_by(|x, y| x.0.total_cmp(&y.0));
    if let Some((_, r)) = point {
        return Some(r);
    }
    let end = traces(flexed, values, st, which)
        .into_iter()
        .map(|(r, a, b)| (off(p, screen(a), screen(b)), r))
        .filter(|(d, _)| *d < NEAR)
        .min_by(|x, y| x.0.total_cmp(&y.0));
    match (end, plane) {
        (Some((d, r)), Some(_)) if d < 3.0 => Some(r),
        (_, Some(g)) => Some(DimRef::Plane(g)),
        (Some((_, r)), None) => Some(r),
        (None, None) => None,
    }
}

/// The circle or arc of a sketch under `p` in view `which` (near its edge, within an arc's sweep): what Radial and Diameter
/// Dimension pick.
pub(super) fn circle_at(
    flexed: &Family,
    values: &BTreeMap<String, Val>,
    st: &Staged,
    which: Which,
    p: Pos2,
    screen: &dyn Fn(P2) -> Pos2,
) -> Option<constraints::Round> {
    constraints::sketch_circles(flexed, values, st, which)
        .into_iter()
        .filter_map(|c| {
            let (sc, rim) = (screen(c.centre), screen(P2(c.centre.0 + c.radius, c.centre.1)));
            // Within an arc's sweep, seen on screen (a mirror keeps what lies between its ends).
            let px = |q: Pos2| P2(f64::from(q.x), f64::from(q.y));
            let on_screen = constraints::Round { centre: px(sc), arc: c.arc.map(|a| a.map(|q| px(screen(q)))), ..c };
            on_screen.sweeps(px(p)).then_some((((p - sc).length() - (rim - sc).length()).abs(), c))
        })
        .filter(|(d, _)| *d < NEAR)
        .min_by(|x, y| x.0.total_cmp(&y.0))
        .map(|(_, c)| c)
}

/// The line under `p` in view `which` an angular dimension may measure to (F7c): a reference line, a straight line of a
/// sketch seen flat, or a plane's trace (by the view's drawing), the nearer.
pub(super) fn line_at(
    flexed: &Family,
    values: &BTreeMap<String, Val>,
    st: &Staged,
    which: Which,
    plane: Option<Guid>,
    p: Pos2,
    screen: &dyn Fn(P2) -> Pos2,
) -> Option<DimRef> {
    let view = DimView::of(which);
    let line = constraints::line_faces(flexed, st, which)
        .into_iter()
        .chain(constraints::sketch_faces(flexed, values, st, which))
        .chain(symbol_edges(flexed, values, which))
        .filter(|(r, ..)| constraints::view_way(flexed, r, values, view).is_ok())
        .map(|(r, a, b)| (off(p, screen(a), screen(b)), r))
        .filter(|(d, _)| *d < NEAR)
        .min_by(|x, y| x.0.total_cmp(&y.0));
    let plane = plane.map(DimRef::Plane).filter(|r| constraints::view_way(flexed, r, values, view).is_ok());
    match (line, plane) {
        (Some((d, r)), Some(_)) if d < 3.0 => Some(r),
        (_, Some(r)) => Some(r),
        (Some((_, r)), None) => Some(r),
        (None, None) => None,
    }
}

/// Whether line `b` may follow `refs` in an angular dimension: it crosses the last of them (they aren't parallel).
pub(super) fn crosses_last(flexed: &Family, values: &BTreeMap<String, Val>, which: Which, refs: &[DimRef], b: &DimRef) -> bool {
    let view = DimView::of(which);
    let Ok(n) = constraints::view_way(flexed, b, values, view) else { return false };
    let Some(last) = refs.last() else { return true };
    match constraints::view_way(flexed, last, values, view) {
        Ok(m) => (n.0 * m.1 - n.1 * m.0).abs() > 1e-6 * n.length() * m.length(),
        Err(_) => false,
    }
}

/// The segment reference `r` of `flexed` is drawn as in view `which`, or the point it is at, to show it picked.
pub(super) fn drawn_as(flexed: &Family, values: &BTreeMap<String, Val>, st: &Staged, which: Which, r: &DimRef) -> Option<(P2, P2)> {
    match r {
        DimRef::Plane(g) => flexed.planes.iter().find(|p| p.guid == *g).and_then(|p| super::views::plane_trace(st, which, &p.frame())),
        DimRef::Point(f, l, _) => constraints::sketch_circles(flexed, values, st, which)
            .into_iter()
            .find(|c| c.r == DimRef::Sketch(*f, *l))
            .map(|c| c.centre)
            .or_else(|| curve_points(flexed, values, st, which).into_iter().find(|(_, x)| x == r).map(|(at, _)| at))
            .map(|at| (at, at)),
        _ => traces(flexed, values, st, which).into_iter().find(|(e, ..)| e == r).map(|(_, a, b)| (a, b)),
    }
}

impl FamilyEditor {
    /// Aligned Dimension (DI): the tool, in a plan or an elevation of a family that isn't adaptive; the selection goes.
    pub(crate) fn dimension_tool(&mut self) {
        // While a form is sketched, where the view sees its plane flat.
        if self.sketch.is_some() {
            self.sketch_dimension_tool(DimKind::Aligned);
            return;
        }
        if self.editing_2d() {
            self.drop_tools();
            self.views.dimensioning = Some(Vec::new());
            self.last_tool = Some("Aligned Dimension");
        }
    }

    /// Radial Dimension or Diameter Dimension (F7b): pick a circle or an arc of a sketch seen flat, then click where it goes;
    /// Angular Dimension (F7c): pick lines that cross, then click where its arc goes.
    pub(crate) fn radial_tool(&mut self, kind: DimKind) {
        if self.sketch.is_some() {
            self.sketch_dimension_tool(kind);
            return;
        }
        if self.editing_2d() {
            self.drop_tools();
            self.views.dimensioning = Some(Vec::new());
            self.views.dim_kind = kind;
            self.last_tool = Some(match kind {
                DimKind::Aligned => "Aligned Dimension",
                DimKind::Radial => "Radial Dimension",
                DimKind::Diameter => "Diameter Dimension",
                DimKind::Angular => "Angular Dimension",
            });
        }
    }

    /// Align (AL): the tool, as Aligned Dimension's. While a form is sketched, its lines are aligned (F7b): Modify's picks
    /// stay, the Draw panel's shape goes.
    pub(crate) fn align_tool(&mut self) {
        // {3D}: on what the picture shows, as seen on the work plane.
        if self.aligns_in_3d() {
            self.drop_tools();
            self.views.aligning = Some(None);
            self.last_tool = Some("Align");
            return;
        }
        if self.editing_2d() {
            if let Some(s) = self.sketch.as_mut() {
                s.tool = None;
                s.points.clear();
                s.align_from = None;
                s.trim = None;
                s.edit = None;
                s.selected_dim = None;
                self.views.dimensioning = None;
                self.views.witnessing = None;
                self.views.aligning = Some(None);
                return;
            }
            self.drop_tools();
            self.views.aligning = Some(None);
            self.last_tool = Some("Align");
        }
    }

    /// Every tool of the views put down and the selection let go.
    pub(super) fn drop_tools(&mut self) {
        self.views.symbol = None;
        self.views.corner = None;
        self.views.drawing = None;
        self.views.measuring = None;
        self.views.cutting = None;
        self.views.painting = None;
        self.views.picking = None;
        self.views.dimensioning = None;
        self.views.witnessing = None;
        self.views.dim_kind = DimKind::Aligned;
        self.views.aligning = None;
        self.views.align_lock = None;
        self.views.pivoting = None;
        self.views.modify = None;
        self.views.pasting = None;
        self.let_everything_go();
    }

    /// The dimension selected, while it alone is and the family has it.
    pub(crate) fn selected_dimension(&self) -> Option<Guid> {
        match self.only_selected() {
            Some(super::select_box::Picked::Dimension(g)) => Some(g),
            _ => None,
        }
    }

    /// Edit Witness Lines: on the aligned dimension selected, in a plan or an elevation; clicks then add or take
    /// off its references. Else a note of what it needs.
    pub(crate) fn witness_tool(&mut self) {
        let aligned = |g: &Guid| self.dimensions.iter().any(|d| d.guid == *g && d.kind == DimKind::Aligned && !d.alignment);
        let Some(g) = self.selected_dimension().filter(|g| self.editing_2d() && self.sketch.is_none() && aligned(g)) else {
            self.views.status = Some(t("Edit Witness Lines: select an aligned dimension in a plan or an elevation first.").to_string());
            return;
        };
        self.drop_tools();
        self.views.witnessing = Some(g);
        self.selection.apply(&[super::select_box::Picked::Dimension(g)], super::select_box::How::Replace);
        self.last_tool = Some("Edit Witness Lines");
    }

    /// Edit Witness Lines' click on reference `r`: dimension `g` with it added or taken off, if its constraints still solve; a
    /// note of what that cost, or why not.
    pub(super) fn witness(&mut self, g: Guid, r: DimRef) -> Result<Option<String>, String> {
        let f = self.family()?;
        let values = self.values();
        let flexed = f.flexed(&values).map_err(|e| e.to_string())?;
        let Some(d) = self.dimensions.iter().find(|d| d.guid == g) else {
            self.views.witnessing = None;
            return Err(t("The dimension is gone: Edit Witness Lines ends.").to_string());
        };
        let (changed, note) = witnessed(&flexed, &values, d, r)?;
        self.try_dimensions(|dims| {
            if let Some(d) = dims.iter_mut().find(|d| d.guid == g) {
                *d = changed;
            }
        })
        .map_err(said)?;
        Ok(note)
    }

    /// The draft's family with `change` made to its dimensions, if its constraints still solve for the type previewed: else
    /// why not, nothing changed.
    fn try_dimensions(&mut self, change: impl FnOnce(&mut Vec<FamilyDimension>)) -> Result<(), Unsat> {
        // While a form is sketched, the sketch's dimensions, its lines driven by them.
        if self.sketch.is_some() {
            return self.sketch_try(change);
        }
        let mut f = self.family().map_err(Unsat::from)?;
        change(&mut f.dimensions);
        let values = self.values();
        f.solve(&values)?;
        self.dimensions = f.dimensions;
        Ok(())
    }

    /// The selected dimension's label set (`None`: taken off). Refused as over-constrained where it adds nothing to what holds
    /// the planes already.
    /// A reporting parameter is one dimension's: one another dimension reports already is refused.
    pub(crate) fn set_label(&mut self, g: Guid, label: Option<String>) -> Result<(), String> {
        if let Some(l) = label.as_deref()
            && self.params.iter().any(|p| p.name == l && p.original.reporting)
        {
            let sketched = self.sketch.as_ref().map(|s| s.dims.as_slice()).unwrap_or_default();
            if let Some(k) = self.dimensions.iter().chain(sketched).position(|d| d.guid != g && d.label.as_deref() == Some(l)) {
                return Err(tf("Dimension {} reports `{}` already: a reporting parameter is one dimension's.", &[&(k + 1).to_string(), l]));
            }
        }
        self.try_dimensions(|dims| {
            if let Some(d) = dims.iter_mut().find(|d| d.guid == g) {
                d.label = label;
            }
        })
        .map_err(said)
    }

    /// Segment `i` of dimension `g` locked at the length it has now, or unlocked.
    pub(crate) fn toggle_lock(&mut self, g: Guid, i: usize, length: f64) -> Result<(), String> {
        self.try_dimensions(|dims| {
            if let Some(d) = dims.iter_mut().find(|d| d.guid == g) {
                if d.is_locked(i) {
                    d.locked.retain(|l| l.segment != i);
                } else {
                    d.locked.push(Lock { segment: i, length });
                    d.locked.sort_by_key(|l| l.segment);
                }
            }
        })
        .map_err(said)
    }

    /// Dimension `g`'s equality turned on or off.
    pub(crate) fn toggle_equal(&mut self, g: Guid) -> Result<(), String> {
        self.try_dimensions(|dims| {
            if let Some(d) = dims.iter_mut().find(|d| d.guid == g) {
                d.equal = !d.equal;
            }
        })
        .map_err(said)
    }

    /// Dimension `g` taken away.
    pub(crate) fn delete_dimension(&mut self, g: Guid) {
        if self.sketch.is_some() {
            self.delete_sketch_dimension(g);
            return;
        }
        self.dimensions.retain(|d| d.guid != g);
        self.selection.forget(super::select_box::Picked::Dimension(g));
    }

    /// Remove witnesses to the deleted geometry, preserving plane witnesses with the same GUID.
    pub(crate) fn forget_geometry_reference(&mut self, g: Guid) {
        let mut f = Family { dimensions: std::mem::take(&mut self.dimensions), ..Family::default() };
        f.forget_geometry_reference(g);
        self.dimensions = f.dimensions;
    }

    /// Edits a drag or Align worked out, made to the draft: planes moved along their normals, extrusion ends given numbers, a
    /// label's parameter given its new value in the type previewed (an instance parameter's, its default).
    pub(crate) fn apply_edits(&mut self, edits: Vec<Edit>) {
        // What the solve read the numbers as: a point's coordinate it left where it was keeps what places it.
        let values = self.values();
        for e in edits {
            match e {
                Edit::Plane(g, at) => {
                    if let Some(p) = self.planes.iter_mut().find(|p| p.guid == g) {
                        let z = p.frame().z;
                        let d = at - (p.start[0] * z[0] + p.start[1] * z[1] + p.start[2] * z[2]);
                        for (k, n) in z.iter().enumerate() {
                            p.start[k] += n * d;
                            p.end[k] += n * d;
                        }
                    }
                }
                Edit::End(i, end, v) => {
                    if let Some(f) = self.forms.get_mut(i) {
                        let slot = match end {
                            bimcraft_core::family::Extent::Start => &mut f.from,
                            bimcraft_core::family::Extent::End => &mut f.to,
                        };
                        *slot = number_text(v);
                    }
                }
                // Only the coordinate that moved is written: a face aligned to a plane holds the face there, and its corners
                // still slide along it, each keeping the formula that places it across.
                Edit::Point(i, k, spot, p) => self.shift_sketch_point(i, k, spot, p, &values),
                Edit::Line(g, by) => {
                    // The line and the lines drawn on it, as far down as they go.
                    let mut moving = vec![g];
                    for l in self.lines.iter_mut() {
                        let on = match l.host {
                            PlaneRef::Line(h, _) => moving.contains(&h),
                            PlaneRef::Plane(_) => false,
                        };
                        if l.guid == g || on {
                            for (k, d) in by.iter().enumerate() {
                                l.start[k] += d;
                                l.end[k] += d;
                            }
                            moving.push(l.guid);
                        }
                    }
                    for line in &mut self.model_lines {
                        if line.guid == g || matches!(line.host, PlaneRef::Line(host, _) if moving.contains(&host)) {
                            for (k, delta) in by.iter().enumerate() {
                                line.start[k] += delta;
                                line.end[k] += delta;
                            }
                        }
                    }
                }
                Edit::LineEnds(g, start, end) => {
                    if let Some(l) = self.model_lines.iter_mut().find(|l| l.guid == g) {
                        l.start = start;
                        l.end = end;
                    }
                    if let Some(l) = self.lines.iter_mut().find(|l| l.guid == g) {
                        l.start = start;
                        l.end = end;
                    }
                }
                Edit::Turn(i, k, t) => self.turn_sketch_arc(i, k, t),
                Edit::Curve(i, k, now) => {
                    let Some(ft) = self.forms.get(i) else { continue };
                    let Ok(mut f) = ft.form() else { continue };
                    let Some(line) = f.plane_line_mut(k) else { continue };
                    if line.follow(&now, &mut super::sketch::reader(&values)).is_ok() {
                        let tag = ft.tag;
                        self.forms[i] = FormText::again(&f, tag);
                    }
                }
                Edit::PivotAngle(..) => super::pivot::apply_angle(&mut self.lines, &mut self.planes, &e),
                Edit::PlaneTurn(g, [start, end, up]) => {
                    if let Some(p) = self.planes.iter_mut().find(|p| p.guid == g) {
                        (p.start, p.end, p.up) = (start, end, up);
                    }
                }
                Edit::FormShift(i, by) => self.shift_sketch(i, by),
                Edit::Parameter(name, v) => {
                    let Some(at) = self.param_at(&name) else { continue };
                    let text = number_text(v);
                    if self.params[at].instance {
                        self.params[at].value = text;
                    } else if let Some((_, set)) = self.types.get_mut(self.picked) {
                        set.insert(name, text);
                    }
                }
            }
        }
    }

    /// Form `i`'s sketch (and a blend's top) slid `by` along its plane's axes, each coordinate keeping its formula.
    fn shift_sketch(&mut self, i: usize, by: [f64; 2]) {
        use bimcraft_core::family::sketch::FormCurve;
        let Some(ft) = self.forms.get(i) else { return };
        let Ok(mut f) = ft.form() else { return };
        let plus = |e: &mut Expr, d: f64| {
            *e = match &*e {
                Expr::Number(v) => Expr::Number(v + d),
                Expr::Formula(s) if d < 0.0 => Expr::Formula(format!("({s}) - {}", number_text(-d))),
                Expr::Formula(s) => Expr::Formula(format!("({s}) + {}", number_text(d))),
            }
        };
        let at = |p: &mut [Expr; 2]| {
            plus(&mut p[0], by[0]);
            plus(&mut p[1], by[1]);
        };
        for l in f.sketch.iter_mut().chain(f.top.iter_mut()) {
            match &mut l.curve {
                FormCurve::Line { start, end, .. } => {
                    at(start);
                    at(end);
                }
                FormCurve::Circle { centre, .. } | FormCurve::Ellipse { centre, .. } => at(centre),
                FormCurve::Spline { control: points, .. } | FormCurve::Fit { points, .. } => points.iter_mut().for_each(at),
            }
        }
        let tag = ft.tag;
        self.forms[i] = FormText::again(&f, tag);
    }

    /// Line `k` of form `i`'s sketch, an arc, turning `t` degrees, a number.
    fn turn_sketch_arc(&mut self, i: usize, k: usize, t: f64) {
        use bimcraft_core::family::sketch::FormCurve;
        let Some(ft) = self.forms.get(i) else { return };
        let Ok(mut f) = ft.form() else { return };
        let Some(FormCurve::Line { turn, .. }) = f.sketch.get_mut(k).map(|l| &mut l.curve) else { return };
        *turn = Some(Expr::Number(t));
        let tag = ft.tag;
        self.forms[i] = FormText::again(&f, tag);
    }

    /// Plane `g` dragged to `to` along its normal, through its constraints: done, or "Constraints are not satisfied".
    pub(super) fn drag_through(&mut self, g: Guid, to: f64) {
        let Ok(f) = self.family() else { return };
        match f.drag_plane(&self.values(), g, to) {
            Ok(edits) => self.apply_edits(edits),
            Err(e) if e.dims.is_empty() && !e.message.starts_with(NOT_SATISFIED) => {
                self.views.status = Some(e.message);
            }
            Err(e) => {
                self.views.drag = None;
                self.unsatisfied(e, Retry::Drag(g, to));
            }
        }
    }

    /// Align: `target` moved onto `reference`, with its padlock left at `at` (the view's mm) in view `which`.
    pub(super) fn align_through(&mut self, reference: DimRef, target: DimRef, at: P2, which: Which) {
        let Ok(f) = self.family() else { return };
        // What Align would move, pinned, keeps its place (FE-17).
        let form = |g: Guid| f.forms.iter().position(|x| x.guid == g).map(Picked::Form);
        let moved = match target {
            DimRef::Plane(g) => Some(Picked::Plane(g)),
            DimRef::Line(g, _) | DimRef::LinePoint(g, _) => Some(Picked::Line(g)),
            DimRef::ModelLine(g) | DimRef::ModelLinePoint(g, _) => Some(Picked::ModelLine(g)),
            DimRef::Symbol(g, ..) => f.symbols.iter().position(|y| y.guid == g).map(Picked::Symbol),
            DimRef::Form(g, _) | DimRef::Sketch(g, _) | DimRef::Point(g, _, _) => form(g),
        };
        if let Some(e) = moved.and_then(|p| self.pinned_refusal(&[p])) {
            self.views.status = Some(e);
            return;
        }
        match constraints::align(&f, &self.values(), &reference, &target) {
            Ok(edits) => {
                // What it turned or moved must still build: a draft sound before stays sound, else it is as it was.
                let sound = |f: &Family| super::checked(f).is_ok();
                let was = sound(&f).then(|| {
                    let lines = (self.lines.clone(), self.model_lines.clone());
                    (self.forms.clone(), self.planes.clone(), lines, self.params.clone(), self.types.clone())
                });
                self.apply_edits(edits);
                if let Some(was) = was
                    && let Err(e) = self.family().and_then(|f| super::checked(&f))
                {
                    (self.forms, self.planes, (self.lines, self.model_lines), self.params, self.types) = was;
                    self.views.status = Some(tf("Align can't put it there: {}", &[&e]));
                    return;
                }
                // A pivoted plane or line turned onto it is held there by its swing, which a lock can't add to (FE-10).
                let pivoted = match target {
                    DimRef::Plane(g) => f.planes.iter().any(|p| p.guid == g && p.pivot.is_some()),
                    DimRef::Line(g, _) => f.lines.iter().any(|l| l.guid == g && l.pivot.is_some()),
                    _ => false,
                };
                if !pivoted {
                    self.views.align_lock = Some((reference, target, at, which));
                }
            }
            Err(e) if e.dims.is_empty() && !e.message.starts_with(NOT_SATISFIED) => {
                self.views.status = Some(e.message);
            }
            Err(e) => {
                self.views.align_pending = Some((reference, target, at, which));
                self.unsatisfied(e, Retry::Align(reference, target));
            }
        }
    }

    /// Align's padlock clicked: the two references it aligned locked together.
    pub(super) fn lock_alignment(&mut self) {
        let Some((reference, target, at, which)) = self.views.align_lock.take() else { return };
        let Some(st) = self.views.staged_for(which) else { return };
        let at = st.from_view(which, at);
        self.lock_aligned(reference, target, at, DimView::of(which));
    }

    /// Align's padlock clicked in {3D}: the lock is the view's that sees the work plane flat.
    pub(super) fn lock_alignment_3d(&mut self) {
        let Some((reference, target, at, view)) = self.views.align_lock_3d.take() else { return };
        self.lock_aligned(reference, target, at, view);
    }

    /// The two references aligned locked together by a dimension of view `view` through `at` (the family's axes).
    fn lock_aligned(&mut self, reference: DimRef, target: DimRef, at: [f64; 3], view: DimView) {
        let lock = FamilyDimension {
            id: 0,
            guid: Guid::new(),
            pinned: false,
            view,
            refs: vec![reference, target],
            at,
            label: None,
            locked: vec![Lock { segment: 0, length: 0.0 }],
            equal: false,
            alignment: true,
            kind: DimKind::Aligned,
        };
        let before = self.dimensions.clone();
        if let Err(e) = self.try_dimensions(|dims| dims.push(lock)) {
            self.views.status = Some(said(e));
        } else if let Err(e) = self.family().and_then(|f| super::checked(&f)) {
            // A lock the family can't keep (references that aren't parallel as drawn) isn't left behind.
            self.dimensions = before;
            self.views.status = Some(e);
        }
    }

    /// "Constraints are not satisfied" asked, about what `e` says.
    pub(crate) fn unsatisfied(&mut self, e: Unsat, retry: Retry) {
        let dims = e.dims.iter().filter_map(|k| self.dimensions.get(*k).map(|d| d.guid)).collect();
        self.views.unsatisfied = Some(Unsatisfied { message: e.message, dims, retry });
    }

    /// The constraints of dimensions `dims` taken off (Remove Constraints): labels, locks and equality; Align's locks go.
    fn remove_constraints(&mut self, dims: &[Guid]) {
        let places: Vec<usize> = dims.iter().filter_map(|g| self.dimensions.iter().position(|d| d.guid == *g)).collect();
        let mut f = Family { dimensions: std::mem::take(&mut self.dimensions), ..Family::default() };
        f.remove_constraints(&places);
        self.dimensions = f.dimensions;
    }

    /// Why Family Types' Apply or OK can't take the draft's values: a type its constraints can't be solved for. Asked as
    /// "Constraints are not satisfied"; true when it was.
    pub(super) fn constraints_refusal(&mut self, ok: bool) -> bool {
        let Ok(f) = self.family() else { return false };
        for (name, _) in &self.types {
            let Ok(values) = f.values(name, &self.preview_params) else { continue };
            if let Err(e) = f.solve(&values) {
                let e = Unsat { message: format!("{name}: {}", e.message), ..e };
                self.unsatisfied(e, Retry::Types { ok });
                return true;
            }
        }
        false
    }

    /// Revit's "Constraints are not satisfied": what can't hold, the dimensions in it highlighted in the view; Remove
    /// Constraints takes theirs off and does what was being done, Cancel leaves the draft as it was before it.
    pub(crate) fn constraints_dialog(&mut self, ctx: &Context) {
        let Some(u) = self.views.unsatisfied.clone() else { return };
        let (mut remove, mut cancel) = (false, false);
        let r = Modal::new(UiId::unique("family-constraints"), t(UNSATISFIED)).icon(crate::icons::Icon::Dimension).width(480.0).show(
            ctx,
            |ui| {
                crate::popup::body(ui, |ui| {
                    ui.label(&u.message);
                });
                crate::popup::footer(ui, |ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        cancel = ui.button(t("Cancel")).clicked();
                        remove = ui.add_enabled(!u.dims.is_empty(), egui::Button::new(t("Remove Constraints"))).clicked();
                    });
                });
            },
        );
        if remove {
            self.views.unsatisfied = None;
            // What it was before the constraints come off: a retry refused puts it back, leaving neither.
            let before = self.draft();
            self.remove_constraints(&u.dims);
            match u.retry {
                Retry::Drag(g, to) => self.drag_through(g, to),
                Retry::Align(a, b) => {
                    if let Some((_, _, at, which)) = self.views.align_pending.take() {
                        self.align_through(a, b, at, which);
                    }
                }
                Retry::Modify(a) => {
                    if !self.modify_again(a) {
                        self.put_back(before);
                    }
                }
                Retry::Types { ok } => {
                    self.document.dialog_saved = Some(self.draft());
                    if ok {
                        self.dialog = None;
                        self.document.dialog_saved = None;
                        self.types_closed();
                    }
                }
            }
        } else if cancel || r.should_close() {
            self.views.unsatisfied = None;
            self.views.align_pending = None;
        }
    }

    /// Create Parameter…: Parameter Properties for the label of the selected dimension, a length (Type or Instance, reporting
    /// or not), made with the dimension's length as its value and given to it as its label.
    pub(crate) fn create_parameter_dialog(&mut self, ctx: &Context) {
        let Some(mut c) = self.views.creating.take() else { return };
        let (mut ok, mut cancel) = (false, false);
        let r = Modal::new(UiId::unique("family-dimension-parameter"), t("Parameter Properties"))
            .icon(crate::icons::Icon::Parameters)
            .width(420.0)
            .show(ctx, |ui| {
                crate::popup::body(ui, |ui| {
                    Grid::new("family-dimension-parameter-grid").num_columns(2).spacing(vec2(12.0, 6.0)).show(ui, |ui| {
                        let l = ui.label(t("Name"));
                        ui.add(TextEdit::singleline(&mut c.name).desired_width(220.0)).labelled_by(l.id);
                        ui.end_row();
                        ui.label("");
                        ui.horizontal(|ui| {
                            ui.radio_value(&mut c.instance, false, t("Type"));
                            ui.radio_value(&mut c.instance, true, t("Instance"));
                        });
                        ui.end_row();
                        // A nested instance's label is a family type of its family's category; a dimension's may report.
                        if let Some((_, of)) = c.nested {
                            ui.label(t("Type of Parameter:"));
                            ui.label(t("Family Type"));
                            ui.end_row();
                            ui.label(t("Category:"));
                            ui.label(category_label(of));
                        } else {
                            ui.label("");
                            ui.checkbox(&mut c.reporting, t("Reporting Parameter"));
                        }
                        ui.end_row();
                    });
                    if let Some(e) = &c.error {
                        ui.label(RichText::new(e).color(pal().error));
                    }
                });
                crate::popup::footer(ui, |ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        cancel = ui.button(t("Cancel")).clicked();
                        ok = ui.add(crate::popup::primary(t("OK"))).clicked();
                    });
                });
            });
        if cancel || r.should_close() {
            return;
        }
        if ok {
            match self.create_label(&c) {
                Ok(()) => return,
                Err(e) => c.error = Some(e),
            }
        }
        self.views.creating = Some(c);
    }

    /// The parameter `c` asks for made and given to its dimension as its label: refused, the draft as it was, where the name
    /// is taken or empty or the label would over-constrain.
    fn create_label(&mut self, c: &Creating) -> Result<(), String> {
        let name = c.name.trim();
        if name.is_empty() {
            return Err(t("a parameter needs a name").to_string());
        }
        if self.param_at(name).is_some() || self.sketch_params().iter().any(|(n, _)| n == name) {
            return Err(tf("there's a parameter `{}` already", &[name]));
        }
        // A nested instance's: a family type of its family's category, labelling it (T24).
        if let Some((i, of)) = c.nested {
            let p = Parameter {
                name: name.to_string(),
                kind: Holds::FamilyType,
                of: Some(of),
                instance: c.instance,
                value: Value::Null,
                ..Parameter::default()
            };
            self.params.push(ParamText::of(&p));
            self.set_nested_label(i, Some(name.to_string()));
            return Ok(());
        }
        let angular = self.dimensions_now().iter().any(|d| d.guid == c.dim && d.kind == DimKind::Angular);
        let length = self.dimension_length(c.dim).unwrap_or(if angular { 90.0 } else { 1000.0 });
        let kind = if angular { "angle" } else { "length" };
        let p: Parameter =
            serde_json::from_value(json!({"name": name, "kind": kind, "instance": c.instance, "reporting": c.reporting, "value": length}))
                .map_err(|e| e.to_string())?;
        // While a form is sketched, held with the sketch until Finish.
        self.params_held().push(ParamText::of(&p));
        match self.set_label(c.dim, Some(name.to_string())) {
            Ok(()) => Ok(()),
            Err(e) => {
                self.params_held().pop();
                Err(e)
            }
        }
    }

    /// What form `i`'s start and end are, where the type previewed's dimensions set them.
    pub(crate) fn driven_ends(&self, i: usize) -> [Option<f64>; 2] {
        let Some(s) = self.family().ok().filter(Family::constrained).and_then(|f| f.solve(&self.values()).ok()) else { return [None; 2] };
        let at = |e: bimcraft_core::family::Extent| s.ends.iter().find(|(k, x, _)| *k == i && *x == e).map(|(.., v)| *v);
        [at(bimcraft_core::family::Extent::Start), at(bimcraft_core::family::Extent::End)]
    }

    /// Dimension `g`'s first segment's length, flexed for the type previewed.
    pub(crate) fn dimension_length(&self, g: Guid) -> Option<f64> {
        let (f, values) = if self.sketch.is_some() {
            let f = self.sketch_family().ok()?;
            let values = self.sketch_values(&f);
            (f, values)
        } else {
            (self.family().ok()?, self.values())
        };
        let at = f.dimensions.iter().position(|d| d.guid == g)?;
        f.measured(&values).ok()?.get(at)?.first().copied()
    }

    /// The Options Bar of a dimension selected: Label, a length parameter of the family's (an angle, for an angular one), none,
    /// or Create Parameter….
    pub(crate) fn dimension_options(&mut self, ui: &mut Ui, g: Guid) -> Option<String> {
        let d = self.dimensions_now().into_iter().find(|d| d.guid == g)?;
        let one = d.segments() == 1 && !d.alignment;
        let holds = if d.kind == DimKind::Angular { Holds::Angle } else { Holds::Length };
        let mut lengths: Vec<String> = self.params.iter().filter(|p| p.kind == holds).map(|p| p.name.trim().to_string()).collect();
        lengths.extend(self.sketch_params().into_iter().filter(|(_, k)| *k == holds).map(|(n, _)| n));
        let l = ui.label(t("Label"));
        let shown = d.label.clone().unwrap_or_else(|| t(NONE).to_string());
        let mut picked: Option<Option<String>> = None;
        let mut create = false;
        ui.add_enabled_ui(one, |ui| {
            let list = ComboBox::from_id_salt("family-dimension-label").selected_text(shown).width(200.0).show_ui(ui, |ui| {
                if ui.selectable_label(d.label.is_none(), t(NONE)).clicked() {
                    picked = Some(None);
                }
                for name in &lengths {
                    if ui.selectable_label(d.label.as_deref() == Some(name.as_str()), name).clicked() {
                        picked = Some(Some(name.clone()));
                    }
                }
                if ui.selectable_label(false, t(CREATE)).clicked() {
                    create = true;
                }
            });
            list.response.labelled_by(l.id).on_disabled_hover_text(t("Only a dimension of one segment takes a label."));
        });
        if create {
            self.views.creating = Some(Creating { dim: g, ..Creating::default() });
        }
        // Modify | Dimensions > Edit Witness Lines.
        let aligned = d.kind == DimKind::Aligned && !d.alignment;
        if ui.add_enabled(aligned, egui::Button::new(t("Edit Witness Lines"))).clicked() {
            self.witness_tool();
        }
        match picked {
            Some(label) if label != d.label => self.set_label(g, label).err(),
            _ => None,
        }
    }
}

impl Views {
    /// The staged model of view `which`, while it is the one drawn.
    pub(super) fn staged_for(&self, which: Which) -> Option<&Staged> {
        self.cache.as_ref().filter(|c| c.which == which).map(|c| &c.staged)
    }
}

/// What `e` says, as the desktop says it: T19's words for a constraint that adds nothing.
pub(super) fn said(e: Unsat) -> String {
    if e.over && !e.message.starts_with(NOT_SATISFIED) { format!("{}: {}", t(OVER), e.message) } else { e.message }
}

/// Whether reference `b` may join `refs` in a dimension: parallel to those that face a way (a point faces none, so it may).
pub(super) fn parallel(flexed: &Family, values: &BTreeMap<String, Val>, refs: &[DimRef], b: &DimRef) -> bool {
    let way = |r: &DimRef| constraints::direction(flexed, r, values);
    let Ok(n) = way(b) else { return false };
    let Some(n) = n else { return true };
    refs.iter().all(|r| match way(r) {
        Ok(Some(m)) => {
            let c = [n[1] * m[2] - n[2] * m[1], n[2] * m[0] - n[0] * m[2], n[0] * m[1] - n[1] * m[0]];
            (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt() < 1e-6
        }
        Ok(None) => true,
        Err(_) => false,
    })
}

/// Edit Witness Lines: dimension `d` of `flexed` with reference `r` added, in order along the way it measures, or,
/// where it has it, taken off; and a note of what that cost (a lock gone, EQ ended). Why not where it can't: a dimension keeps
/// two references, a labelled one measures one segment, a reference must be parallel to the others, and a reference a locked
/// segment needs stays unless the segments it parts are both locked (they become one, locked at their sum).
pub(super) fn witnessed(
    flexed: &Family,
    values: &BTreeMap<String, Val>,
    d: &FamilyDimension,
    r: DimRef,
) -> Result<(FamilyDimension, Option<String>), String> {
    if d.kind != DimKind::Aligned || d.alignment {
        return Err(t("Edit Witness Lines works on an aligned dimension.").to_string());
    }
    let mut out = d.clone();
    let mut note = None;
    let locked_out = |seg: usize| tf("Segment {} is locked: unlock it to change its witness lines.", &[&(seg + 1).to_string()]);
    if let Some(k) = d.refs.iter().position(|x| *x == r) {
        if d.refs.len() <= 2 {
            return Err(t("A dimension keeps two references at least: delete it to take it away.").to_string());
        }
        let last = d.refs.len() - 1;
        // The segments either side of it: one at an end, two that become one in between.
        let (gone, merged) = if k == 0 {
            (0, None)
        } else if k == last {
            (last - 1, None)
        } else {
            (k - 1, Some(k))
        };
        let lock = |i: usize| d.locked.iter().find(|l| l.segment == i).map(|l| l.length);
        let mut locked: Vec<Lock> = Vec::new();
        match merged {
            None if lock(gone).is_some() => return Err(locked_out(gone)),
            Some(b) => match (lock(gone), lock(b)) {
                (Some(x), Some(y)) => locked.push(Lock { segment: gone, length: x + y }),
                (Some(_), None) => return Err(locked_out(gone)),
                (None, Some(_)) => return Err(locked_out(b)),
                (None, None) => {}
            },
            None => {}
        }
        let after = merged.unwrap_or(gone);
        locked.extend(
            d.locked
                .iter()
                .filter(|l| l.segment != gone && l.segment != after)
                .map(|l| Lock { segment: if l.segment > after { l.segment - 1 } else { l.segment }, length: l.length }),
        );
        locked.sort_by_key(|l| l.segment);
        out.locked = locked;
        out.refs.remove(k);
        if !has_way(flexed, values, &out.refs) {
            return Err(t("What would be left are points alone, which face no way to measure along.").to_string());
        }
        if out.equal && out.segments() < 2 {
            out.equal = false;
            note = Some(t("EQ needs two segments: the dimension is no longer EQ.").to_string());
        }
        return Ok((out, note));
    }
    if d.label.is_some() {
        return Err(t("A labelled dimension measures one segment: take its label off to add a witness line.").to_string());
    }
    if !parallel(flexed, values, &d.refs, &r) {
        return Err(t("Pick a reference parallel to the dimension's.").to_string());
    }
    let Some(m) = d.refs.iter().chain([&r]).find_map(|x| constraints::direction(flexed, x, values).ok().flatten()) else {
        return Err(t("Pick a plane or a line too: points alone face no way to measure along.").to_string());
    };
    let at = |x: &DimRef| constraints::place(flexed, x, values, m).unwrap_or(0.0);
    let s = at(&r);
    let along: Vec<f64> = d.refs.iter().map(at).collect();
    if along.iter().any(|x| (x - s).abs() < 1e-6) {
        return Err(t("That reference lies on one the dimension has: it would measure nothing.").to_string());
    }
    // Its slot: before the first reference past it, the way the dimension's run (either way along its line).
    let rising = along.first() <= along.last();
    let p = along.iter().position(|x| if rising { *x > s } else { *x < s }).unwrap_or(along.len());
    out.refs.insert(p, r);
    // Between two of its references it parts a segment: a lock on that one goes, said so; those after move up one.
    let split = (p > 0 && p < d.refs.len()).then(|| p - 1);
    if let Some(seg) = split.filter(|seg| d.is_locked(*seg)) {
        note = Some(tf("The lock on segment {} went: it is two segments now.", &[&(seg + 1).to_string()]));
    }
    out.locked = d
        .locked
        .iter()
        .filter(|l| Some(l.segment) != split)
        .map(|l| Lock { segment: if l.segment >= p { l.segment + 1 } else { l.segment }, length: l.length })
        .collect();
    Ok((out, note))
}

/// Whether some of `refs` faces a way a dimension between them may measure along: points alone face none.
pub(super) fn has_way(flexed: &Family, values: &BTreeMap<String, Val>, refs: &[DimRef]) -> bool {
    refs.iter().any(|r| matches!(constraints::direction(flexed, r, values), Ok(Some(_))))
}

/// A new dimension in view `which` between `refs`, put in order along the way it measures (its first reference that faces
/// one), its line through `at`. A radial or diameter one (`kind`) measures its one circle.
pub(super) fn new_dimension(
    flexed: &Family,
    values: &BTreeMap<String, Val>,
    st: &Staged,
    which: Which,
    refs: &[DimRef],
    at: P2,
    kind: DimKind,
) -> FamilyDimension {
    let mut placed: Vec<(f64, DimRef)> = Vec::new();
    let m = refs.iter().find_map(|r| constraints::direction(flexed, r, values).ok().flatten());
    for r in refs {
        let s = m.and_then(|m| constraints::place(flexed, r, values, m).ok()).unwrap_or(0.0);
        placed.push((s, *r));
    }
    if kind == DimKind::Aligned {
        placed.sort_by(|a, b| a.0.total_cmp(&b.0));
    }
    FamilyDimension {
        id: 0,
        guid: Guid::new(),
        pinned: false,
        view: DimView::of(which),
        refs: placed.into_iter().map(|(_, r)| r).collect(),
        at: st.from_view(which, at),
        label: None,
        locked: Vec::new(),
        equal: false,
        alignment: false,
        kind,
    }
}

/// The marks of the dimensions of `flexed` (`drawn` flexed) in view `which`, and of `preview` (a dimension being placed) too.
pub(super) fn marks_of(
    drawn: &Family,
    flexed: &Family,
    values: &BTreeMap<String, Val>,
    st: &Staged,
    which: Which,
    preview: Option<FamilyDimension>,
) -> Vec<DimMark> {
    match preview {
        None => constraints::marks(drawn, flexed, values, st, which),
        Some(d) => {
            let mut f = flexed.clone();
            f.dimensions.push(d);
            constraints::marks(drawn, &f, values, st, which)
        }
    }
}

/// The reference under `p` the dimension tool of `kind` picks in view `which` (`plane`, the plane the view's drawing has
/// there): a circle or an arc by its edge for Radial and Diameter, a line for Angular, else a reference (`reference_at`).
#[allow(clippy::too_many_arguments)]
pub(super) fn pick_reference(
    f: &Family,
    values: &BTreeMap<String, Val>,
    st: &Staged,
    which: Which,
    kind: DimKind,
    plane: Option<Guid>,
    p: Pos2,
    screen: &dyn Fn(P2) -> Pos2,
) -> Option<DimRef> {
    match kind {
        DimKind::Radial | DimKind::Diameter => circle_at(f, values, st, which, p, screen).map(|c| c.r),
        DimKind::Angular => line_at(f, values, st, which, plane, p, screen),
        DimKind::Aligned => reference_at(f, values, st, which, plane, p, screen),
    }
}

/// The dimension of `kind` being placed through `at` (the view's mm), the pointer over `under`: once it has its references
/// (`refs`, and `under` where it may join them), drawn as it would be made.
#[allow(clippy::too_many_arguments)]
pub(super) fn placing(
    f: &Family,
    values: &BTreeMap<String, Val>,
    st: &Staged,
    which: Which,
    kind: DimKind,
    refs: &[DimRef],
    under: Option<DimRef>,
    at: P2,
) -> Option<FamilyDimension> {
    if kind.is_round() {
        return (refs.len() == 1).then(|| new_dimension(f, values, st, which, refs, at, kind));
    }
    if refs.is_empty() {
        return None;
    }
    let mut refs = refs.to_vec();
    let fits = |refs: &[DimRef], r: &DimRef| {
        if kind == DimKind::Angular { crosses_last(f, values, which, refs, r) } else { parallel(f, values, refs, r) }
    };
    if let Some(r) = under.filter(|r| !refs.contains(r) && fits(&refs, r)) {
        refs.push(r);
    }
    let enough = refs.len() >= 2 && (kind == DimKind::Angular || has_way(f, values, &refs));
    enough.then(|| new_dimension(f, values, st, which, &refs, at, kind))
}

/// A click of the dimension tool of `kind` with `refs` picked so far, over `under` (the reference there, if one), at `q`
/// (the view's mm): `under` picked, or the dimension placed once it has its references (`refs` cleared for the next). What
/// it placed, or why the click did nothing.
#[allow(clippy::too_many_arguments)]
pub(super) fn dimension_click(
    f: &Family,
    values: &BTreeMap<String, Val>,
    st: &Staged,
    which: Which,
    kind: DimKind,
    refs: &mut Vec<DimRef>,
    under: Option<DimRef>,
    q: P2,
) -> Result<Option<FamilyDimension>, String> {
    let place = |refs: &mut Vec<DimRef>| {
        let d = new_dimension(f, values, st, which, refs, q, kind);
        refs.clear();
        Ok(Some(d))
    };
    if kind.is_round() {
        // Radial or Diameter Dimension: a circle, then a click where it goes.
        return match (refs.first(), under) {
            (None, Some(r)) => {
                refs.push(r);
                Ok(None)
            }
            (Some(_), _) => place(refs),
            _ => Err(t("Pick a circle or an arc, then click where the dimension goes.").to_string()),
        };
    }
    if kind == DimKind::Angular {
        // Angular Dimension: lines one after another, each crossing the one before; a click on nothing places it.
        return match under {
            Some(r) if !crosses_last(f, values, which, refs, &r) => Err(t("Pick a line that crosses the one before.").to_string()),
            Some(r) => {
                if !refs.contains(&r) {
                    refs.push(r);
                }
                Ok(None)
            }
            None if refs.len() >= 2 => place(refs),
            None => Err(t("Pick lines that cross, then click where the dimension goes.").to_string()),
        };
    }
    // Aligned Dimension: references one after another, parallel to the first; a click on nothing places it.
    match under {
        Some(r) if !parallel(f, values, refs, &r) => Err(t("Pick a reference parallel to the first.").to_string()),
        Some(r) => {
            if !refs.contains(&r) {
                refs.push(r);
            }
            Ok(None)
        }
        None if refs.len() >= 2 && has_way(f, values, refs) => place(refs),
        None if refs.len() >= 2 => Err(t("Pick a plane or a line too: points alone face no way to measure along.").to_string()),
        None => Err(t("Pick two references or more, then click where the dimension goes.").to_string()),
    }
}

/// Reference `r`, picked by a dimension tool, lit over view `which`: the line it is drawn as, a ring round a point, a
/// circle or an arc itself.
pub(super) fn paint_picked(
    painter: &Painter,
    f: &Family,
    values: &BTreeMap<String, Val>,
    st: &Staged,
    which: Which,
    r: &DimRef,
    screen: &dyn Fn(P2) -> Pos2,
) {
    let stroke = Stroke::new(2.5, PICKED);
    if let Some(round) = constraints::sketch_circles(f, values, st, which).into_iter().find(|x| x.r == *r) {
        let (centre, radius) = (round.centre, round.radius);
        let (from, sweep) = match round.arc {
            None => (0.0, std::f64::consts::TAU),
            Some([a, m, b]) => {
                let angle = |q: P2| (q.1 - centre.1).atan2(q.0 - centre.0);
                let tau = std::f64::consts::TAU;
                let (to_m, to_b) = ((angle(m) - angle(a)).rem_euclid(tau), (angle(b) - angle(a)).rem_euclid(tau));
                (angle(a), if to_m <= to_b { to_b } else { to_b - tau })
            }
        };
        let pts: Vec<Pos2> = (0..=64)
            .map(|k| {
                let t = from + sweep * f64::from(k) / 64.0;
                screen(P2(centre.0 + radius * t.cos(), centre.1 + radius * t.sin()))
            })
            .collect();
        painter.add(egui::Shape::line(pts, stroke));
        return;
    }
    match drawn_as(f, values, st, which, r) {
        Some((a, b)) if a == b => {
            painter.circle_stroke(screen(a), 5.0, Stroke::new(2.0, PICKED));
        }
        Some((a, b)) => {
            painter.line_segment([screen(a), screen(b)], stroke);
        }
        None => {}
    }
}

/// Where a view's millimetres are on screen, for `view` shown from `min`.
pub(super) fn screen_of(view: View, min: Pos2) -> impl Fn(P2) -> Pos2 {
    move |q: P2| {
        let (x, y) = view.px(q);
        min + vec2(x, y)
    }
}
