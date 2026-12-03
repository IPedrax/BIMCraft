//! The family window's dimensions, drawn (slice 7): each dimension's mark over the plan or elevation (its line, ticks and witnesses, each
//! segment's length or label or EQ, and for the one selected a padlock under each segment and the EQ toggle), the padlocks of Align, the
//! references a tool has picked, the bar of tools and the label of the dimension selected, and the two dialogs (Create Parameter and
//! "Constraints are not satisfied"). The marks and where the padlocks stand are `family::dims`'s (`Shown`); this only draws them. A
//! dimension's text is level, not turned with its line as egui's is.

use bimcraft_core::family::constraints::DimMark;
use bimcraft_core::family::{DimKind, Kind};
use bimcraft_core::geom::P2;
use bimcraft_core::ids::Guid;
use bimcraft_core::units::Units;
use rune::tok::{Theme, type_};
use rune::{Color, El, LineCap, Shape, Tx, canvas as shapes, col, row, text};
use rune_kit::{Button, ButtonVariant, Dialog, Kit, TextInput};

use super::window::{HEIGHT, button};
use crate::app::App;
use crate::family::FamilyDoc;
use crate::family::dims::geom::{V, arcs, degrees, down, equal_at, lock_at, polar, v};
use crate::family::dims::{Tool, pick};
use crate::family::select::Picked;
use crate::lang::t;
use crate::paint::{Palette, rgb8};

fn ink() -> Color {
    rgb8(30, 30, 30)
}

fn muted() -> Color {
    rgb8(120, 120, 120)
}

fn seg(shape: Shape, a: V, b: V, width: f32, color: Color) -> Shape {
    shape.stroke_with(vec![[a.x, a.y], [b.x, b.y]], false, width, LineCap::Butt, color)
}

fn poly(shape: Shape, pts: &[V], closed: bool, width: f32, color: Color) -> Shape {
    shape.stroke_with(pts.iter().map(|p| [p.x, p.y]).collect::<Vec<[f32; 2]>>(), closed, width, LineCap::Butt, color)
}

/// A padlock at `c`: shut, or open (its shackle lifted to one side).
fn padlock(shape: Shape, c: V, locked: bool, color: Color) -> Shape {
    let cy = c.y + 2.5;
    let body = vec![[c.x - 5.0, cy - 3.75], [c.x + 5.0, cy - 3.75], [c.x + 5.0, cy + 3.75], [c.x - 5.0, cy + 3.75]];
    let lift = if locked { 0.0 } else { 3.0 };
    let (l, r) = (c.x - 2.5, c.x + 2.5);
    let top = cy - 3.75;
    let mut shackle = vec![[l, top - if locked { 0.0 } else { lift + 1.0 }]];
    for k in 0..=8 {
        let a = std::f32::consts::PI * k as f32 / 8.0;
        shackle.push([(l + r) / 2.0 - a.cos() * (r - l) / 2.0, top - 4.5 - lift - a.sin() * 2.0 + 2.0]);
    }
    shackle.push([r, top]);
    shape.fill(body, color).stroke_with(shackle, false, 1.6, LineCap::Butt, color)
}

/// `s` centred on `at`, level.
fn note(key: String, at: V, s: String, color: Color) -> El {
    let width = s.chars().count() as f32 * 6.4;
    text(s).key(key).font(type_::LABEL).color(color).inert().pin(Some(at.x - width / 2.0), Some(at.y - 8.0), None, None)
}

/// What a segment reads: EQ over an equal string, else its label and length, else its length.
fn reading(m: &DimMark, i: usize, units: Units) -> String {
    let len = m.lengths.get(i).copied().unwrap_or(0.0);
    let said = |len: f64| if m.kind == DimKind::Angular { degrees(len) } else { units.length(len) };
    match &m.label {
        _ if m.equal && m.lengths.len() > 1 => t("EQ").to_string(),
        Some(l) => format!("{l} = {}", said(len)),
        None => said(len),
    }
}

/// The EQ toggle at `at`: a box with EQ in it, struck through when it is off.
fn equal_box(shape: Shape, labels: &mut Vec<El>, key: String, at: V, on: bool) -> Shape {
    let tone = if on { rgb8(255, 170, 40) } else { muted() };
    let (a, b) = (v(at.x - 11.0, at.y - 7.0), v(at.x + 11.0, at.y + 7.0));
    let mut shape = poly(shape, &[a, v(b.x, a.y), b, v(a.x, b.y)], true, 1.0, tone);
    labels.push(note(key, at, "EQ".to_string(), tone));
    if !on {
        shape = seg(shape, v(a.x, b.y), v(b.x, a.y), 1.0, tone);
    }
    shape
}

/// An aligned dimension's mark.
fn aligned(
    mut shape: Shape,
    labels: &mut Vec<El>,
    m: &DimMark,
    screen: &dyn Fn(P2) -> V,
    selected: bool,
    units: Units,
    color: Color,
) -> Shape {
    let pts: Vec<V> = m.points.iter().map(|p| screen(*p)).collect();
    let (Some(&first), Some(&last)) = (pts.first(), pts.last()) else { return shape };
    let along = (last - first).normalized();
    let along = if along.is_finite() && along.length_sq() > 0.0 { along } else { v(1.0, 0.0) };
    let n = v(-along.y, along.x);
    shape = seg(shape, first - along * 8.0, last + along * 8.0, 1.0, color);
    for p in &pts {
        shape = seg(shape, *p - n * 9.0, *p + n * 9.0, 1.0, color);
        shape = seg(shape, *p - (along + n) * 4.0, *p + (along + n) * 4.0, 1.6, color);
    }
    let up = -down(first, last);
    for (i, w) in pts.windows(2).enumerate() {
        labels.push(note(format!("family-dim-{}-{i}", m.index), w[0] + (w[1] - w[0]) * 0.5 + up * 15.0, reading(m, i, units), color));
        if selected && let Some(at) = lock_at(m, i, screen) {
            let locked = m.locked.get(i).copied().unwrap_or(false);
            shape = padlock(shape, at, locked, if locked { rgb8(255, 170, 40) } else { muted() });
        }
    }
    if selected
        && pts.len() > 2
        && let Some(at) = equal_at(m, screen)
    {
        shape = equal_box(shape, labels, format!("family-dim-{}-eq", m.index), at, m.equal);
    }
    shape
}

/// A radial or diameter dimension's mark: its line from the centre (or across the circle), an arrow where it meets the circle, and R or Ø
/// with its length (or its label and length) past the leader.
fn radial(
    mut shape: Shape,
    labels: &mut Vec<El>,
    m: &DimMark,
    screen: &dyn Fn(P2) -> V,
    selected: bool,
    units: Units,
    color: Color,
) -> Shape {
    let (Some(a), Some(b)) = (m.points.first().map(|p| screen(*p)), m.points.last().map(|p| screen(*p))) else { return shape };
    let along = (b - a).normalized();
    if !along.is_finite() || along.length_sq() == 0.0 {
        return shape;
    }
    let n = v(-along.y, along.x);
    // The leader runs on past the circle to where its text is, clear of the circle.
    let end = b + along * 18.0;
    shape = seg(shape, a, end, 1.0, color);
    let arrow = |shape: Shape, tip: V, way: V| {
        let (p, q) = (tip - way * 9.0 + n * 3.0, tip - way * 9.0 - n * 3.0);
        shape.fill(vec![[tip.x, tip.y], [p.x, p.y], [q.x, q.y]], color)
    };
    shape = arrow(shape, b, along);
    if m.kind == DimKind::Diameter {
        shape = arrow(shape, a, -along);
    }
    let len = m.lengths.first().copied().unwrap_or(0.0);
    let sign = if m.kind == DimKind::Diameter { "Ø" } else { "R" };
    let said = match &m.label {
        Some(l) => format!("{l} = {}", units.length(len)),
        None => format!("{sign} {}", units.length(len)),
    };
    let at = end + v(if along.x >= 0.0 { 4.0 } else { -4.0 } + said.chars().count() as f32 * 3.2 * along.x.signum(), 0.0);
    labels.push(note(format!("family-dim-{}-0", m.index), at, said, color));
    if selected && let Some(at) = lock_at(m, 0, screen) {
        let locked = m.locked.first().copied().unwrap_or(false);
        shape = padlock(shape, at, locked, if locked { rgb8(255, 170, 40) } else { muted() });
    }
    shape
}

/// An angular dimension's mark: an arc between each two of its lines at the radius it was placed at, an arrow at each end of each arc, a
/// short witness along each line, each angle (or EQ, or its label and angle) just outside the middle of its arc.
fn angular(
    mut shape: Shape,
    labels: &mut Vec<El>,
    m: &DimMark,
    screen: &dyn Fn(P2) -> V,
    selected: bool,
    units: Units,
    color: Color,
) -> Shape {
    let Some((vertex, r, segs)) = arcs(m, screen) else { return shape };
    for (i, (a, sweep)) in segs.iter().enumerate() {
        let steps = ((sweep.abs() * r / 4.0).ceil() as usize).clamp(2, 256);
        let pts: Vec<V> = (0..=steps).map(|k| polar(vertex, r, a + sweep * k as f32 / steps as f32)).collect();
        shape = poly(shape, &pts, false, 1.0, color);
        let turn = sweep.signum();
        for (at, out) in [(*a, -turn), (a + sweep, turn)] {
            let tip = polar(vertex, r, at);
            let tangent = v(-at.sin(), at.cos()) * out;
            let radial = v(at.cos(), at.sin());
            let back = tip - tangent * 9.0;
            let (p, q) = (back + radial * 3.0, back - radial * 3.0);
            shape = shape.fill(vec![[tip.x, tip.y], [p.x, p.y], [q.x, q.y]], color);
        }
        let mid = a + sweep / 2.0;
        let dir = v(mid.cos(), mid.sin());
        labels.push(note(format!("family-dim-{}-{i}", m.index), vertex + dir * (r + 18.0), reading(m, i, units), color));
        if selected && let Some(at) = lock_at(m, i, screen) {
            let locked = m.locked.get(i).copied().unwrap_or(false);
            shape = padlock(shape, at, locked, if locked { rgb8(255, 170, 40) } else { muted() });
        }
    }
    // A witness along each line, across the arc.
    for p in m.points.iter().skip(1) {
        let d = (screen(*p) - vertex).normalized();
        if d.is_finite() {
            shape = seg(shape, vertex + d * (r - 6.0).max(0.0), vertex + d * (r + 6.0), 1.0, color);
        }
    }
    if selected
        && segs.len() > 1
        && let Some(at) = equal_at(m, screen)
    {
        shape = equal_box(shape, labels, format!("family-dim-{}-eq", m.index), at, m.equal);
    }
    shape
}

fn layer(key: &'static str, shape: Shape) -> El {
    shapes(shape).key(key).inert().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
}

/// What the dimensions lay over the plan or elevation shown: every mark, Align's padlocks, the references a tool has picked.
pub fn overlay(s: &App, doc: &FamilyDoc) -> Vec<El> {
    let (Some(made), Some(drawn)) = (doc.views.current().filter(|_| !doc.scene.on), doc.family()) else { return Vec::new() };
    let units = s.session.model.units;
    let screen = |q: P2| {
        let (x, y) = made.lines.view.px(q);
        v(x, y)
    };
    let pal = Palette::dark();
    let shown = &doc.dims.shown;
    let unsatisfied: Vec<Guid> = doc.dims.unsatisfied.as_ref().map(|u| u.dims.clone()).unwrap_or_default();
    let (mut shape, mut labels) = (Shape::new(), Vec::new());
    for m in &shown.marks {
        let g = drawn.dimensions.get(m.index).map(|d| d.guid);
        let picked = g.is_some_and(|g| doc.selection.contains(Picked::Dimension(g)) || unsatisfied.contains(&g));
        let color = if picked { pal.accent } else { ink() };
        if m.alignment {
            if let Some((_, at)) = shown.locks.iter().find(|(i, _)| *i == m.index) {
                shape = padlock(shape, *at, true, if picked { pal.accent } else { rgb8(60, 130, 220) });
            }
        } else if m.kind == DimKind::Angular {
            shape = angular(shape, &mut labels, m, &screen, picked, units, color);
        } else if m.kind != DimKind::Aligned {
            shape = radial(shape, &mut labels, m, &screen, picked, units, color);
        } else {
            shape = aligned(shape, &mut labels, m, &screen, picked, units, color);
        }
    }
    // Align's padlock, waiting, open beside what was aligned.
    if let Some(at) = shown.offer_at() {
        shape = padlock(shape, at, false, pal.accent);
    }
    // The references the tool in hand has picked, lit: the line each is drawn as, or a ring round a point.
    for r in &doc.dims.picked {
        match pick::drawn_as(&made.family, &made.values, &made.staged, made.which, r) {
            Some((a, b)) if a == b => {
                let c = screen(a);
                let ring: Vec<V> = (0..16).map(|k| polar(c, 5.0, std::f32::consts::TAU * k as f32 / 16.0)).collect();
                shape = poly(shape, &ring, true, 2.0, pal.accent);
            }
            Some((a, b)) => shape = seg(shape, screen(a), screen(b), 2.5, pal.accent),
            None => {}
        }
    }
    let mut out = vec![layer("family-dimensions", shape)];
    out.extend(labels);
    out
}

/// The tools' buttons, and for a dimension selected its label: none, a length parameter of the family's (an angle, for an angular one), or
/// Create Parameter.
pub fn bar(doc: &FamilyDoc, th: &Theme) -> El {
    let mut bar = row().key("family-dimensions-bar").w_full().h(HEIGHT).px(10.0).gap(8.0).center_y().fill(th.card);
    for (key, label, tool) in [
        ("family-tool-dimension", "Aligned Dimension", Tool::Dimension(DimKind::Aligned)),
        ("family-tool-radial", "Radial", Tool::Dimension(DimKind::Radial)),
        ("family-tool-diameter", "Diameter", Tool::Dimension(DimKind::Diameter)),
        ("family-tool-angular", "Angular", Tool::Dimension(DimKind::Angular)),
        ("family-tool-align", "Align", Tool::Align),
    ] {
        bar = bar.child(button(key.into(), t(label).to_string(), doc.dims.tool == Some(tool), th, move |s: &mut App, _: &mut Tx| {
            match tool {
                Tool::Dimension(kind) => s.family_dimension_tool(kind),
                Tool::Align => s.family_align_tool(),
                Tool::Pivot(_) => false,
            };
        }));
    }
    // Pivot, on a reference line or a plane of the family's own that is selected; Remove Pivot where it has one.
    if let Some(g) = doc.pivot_candidate() {
        let lit = matches!(doc.dims.tool, Some(Tool::Pivot(_)));
        bar = bar.child(button("family-tool-pivot".into(), t("Pivot").to_string(), lit, th, |s: &mut App, _: &mut Tx| {
            s.family_pivot_tool();
        }));
        if doc.draft_pivot(g).is_some() {
            bar = bar.child(button("family-remove-pivot".into(), t("Remove Pivot").to_string(), false, th, |s: &mut App, _: &mut Tx| {
                s.family_remove_pivot();
            }));
        }
    }
    let (Some(f), Some(g)) = (doc.family(), doc.selected_dimension()) else { return bar };
    let Some(d) = f.dimensions.iter().find(|d| d.guid == g) else { return bar };
    // Only a dimension of one segment takes a label.
    if d.segments() != 1 || d.alignment {
        return bar;
    }
    let holds = if d.kind == DimKind::Angular { Kind::Angle } else { Kind::Length };
    bar = bar.child(text(t("Label").to_string()).key("family-label-name").font(type_::LABEL).color(th.text_secondary));
    bar = bar.child(button("family-label-none".into(), t("<None>").to_string(), d.label.is_none(), th, |s: &mut App, _: &mut Tx| {
        s.family_set_label(None);
    }));
    for (i, p) in f.parameters.iter().filter(|p| p.kind == holds).enumerate() {
        let name = p.name.trim().to_string();
        let lit = d.label.as_deref() == Some(name.as_str());
        let picked = name.clone();
        bar = bar.child(button(format!("family-label-{i}"), name, lit, th, move |s: &mut App, _: &mut Tx| {
            s.family_set_label(Some(picked.clone()));
        }));
    }
    bar.child(button("family-label-create".into(), t("Create Parameter…").to_string(), false, th, |s: &mut App, _: &mut Tx| {
        s.family_create_open();
    }))
}

#[cfg(test)]
mod tests;

/// "Constraints are not satisfied", and Create Parameter's Parameter Properties, over the window.
pub fn layers(s: &App, k: &Kit, layer: &mut Vec<El>) {
    let Some(doc) = s.families.active_doc() else { return };
    if let Some(u) = &doc.dims.unsatisfied {
        let body = col()
            .key("family-constraints-body")
            .w_full()
            .padding(16.0)
            .child(text(u.message.clone()).font(k.ty.ui).color(k.c.text_base).wrap().w_full());
        let mut footer = row().key("family-constraints-footer").w_full().padding(16.0).gap(8.0).justify_end().child(
            Button::new(t("Cancel").to_string())
                .on_press(|s: &mut App| s.family_answer_unsatisfied(false))
                .build(k)
                .key("family-constraints-cancel"),
        );
        if !u.dims.is_empty() {
            footer = footer.child(
                Button::new(t("Remove Constraints").to_string())
                    .variant(ButtonVariant::Submit)
                    .on_press(|s: &mut App| s.family_answer_unsatisfied(true))
                    .build(k)
                    .key("family-constraints-remove"),
            );
        }
        Dialog::new("family-constraints", t("Constraints are not satisfied").to_string())
            .width(480.0)
            .fit()
            .open(true)
            .on_close(|s: &mut App| s.family_answer_unsatisfied(false))
            .child(body)
            .child(footer)
            .build(k, layer);
    }
    if let Some(c) = &doc.dims.creating {
        let variant = |on: bool| if on { ButtonVariant::Submit } else { ButtonVariant::default() };
        let name = TextInput::new(&c.name)
            .label(t("Name").to_string())
            .width(None)
            .on_edit(|s: &mut App| s.family_create_edit())
            .on_submit(|s: &mut App, _: &mut Tx| s.family_create_ok())
            .build(k)
            .key("family-parameter-name");
        let mut body = col().key("family-parameter-body").w_full().padding(16.0).gap(10.0).child(name).child(
            row()
                .key("family-parameter-kind")
                .gap(8.0)
                .child(
                    Button::new(t("Type").to_string())
                        .variant(variant(!c.instance))
                        .on_press(|s: &mut App| s.family_create_kind(false))
                        .build(k)
                        .key("family-parameter-type"),
                )
                .child(
                    Button::new(t("Instance").to_string())
                        .variant(variant(c.instance))
                        .on_press(|s: &mut App| s.family_create_kind(true))
                        .build(k)
                        .key("family-parameter-instance"),
                )
                .child(
                    Button::new(t("Reporting Parameter").to_string())
                        .variant(variant(c.reporting))
                        .on_press(|s: &mut App| s.family_create_reporting())
                        .build(k)
                        .key("family-parameter-reporting"),
                ),
        );
        if let Some(why) = &c.error {
            body = body.child(text(why.clone()).key("family-parameter-error").font(k.ty.ui).color(k.c.danger.fg).wrap().w_full());
        }
        let footer = row()
            .key("family-parameter-footer")
            .w_full()
            .padding(16.0)
            .gap(8.0)
            .justify_end()
            .child(
                Button::new(t("Cancel").to_string())
                    .on_press(|s: &mut App| s.family_create_cancel())
                    .build(k)
                    .key("family-parameter-cancel"),
            )
            .child(
                Button::new(t("OK").to_string())
                    .variant(ButtonVariant::Submit)
                    .on_press(|s: &mut App| s.family_create_ok())
                    .build(k)
                    .key("family-parameter-ok"),
            );
        Dialog::new("family-parameter", t("Parameter Properties").to_string())
            .width(420.0)
            .fit()
            .open(true)
            .on_close(|s: &mut App| s.family_create_cancel())
            .child(body)
            .child(footer)
            .build(k, layer);
    }
}
