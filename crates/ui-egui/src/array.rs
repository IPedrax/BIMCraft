//! Modify > Array (AR): the selection copied in a row, round a centre, in rows and columns, along a path or stacked up, as
//! Revit's Array with Archicad's ways of laying the copies out ([arrays](../../../docs/areas/arrays.md)).
//!
//! A dialog asks how: a tile for each layout (Linear, Radial, Matrix, Path, Elevate) and each method (Increment, Revit's
//! Move to 2nd; Distribute, Move to Last; Distribute −1; Spread, a spacing typed and the count from the drag), each drawn,
//! with the number, the spacing or the angle it needs, Group and Associate and Rotate with Path. Then the clicks, the items
//! shown as they would stand under the cursor; the last click runs the core's `array`. An array kept with Group and
//! Associate shows its count on the plan when one of its groups is selected, a number to click and type in, and a grip
//! at the item its spacing measures to, to drag (`canvas.rs`, through `bimcraft_core::array::controls`).

use bimcraft_core::array::{self as core_array, Array as Layout, Fit, Kind};
use bimcraft_core::curves::{Curve, Fields};
use bimcraft_core::geom::P2;
use bimcraft_core::model::{Id, TOL};
use bimcraft_i18n::msg;
use egui::{
    Align, Align2, Color32, Context, Layout as UiLayout, Painter, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, TextEdit, Ui, pos2, vec2,
};
use serde_json::{Value, json};

use crate::icons::Icon;
use crate::lang::{t, tf};
use crate::popup::Modal;
use crate::style::pal;
use crate::{BimApp, Sheet, Status, Tool};

/// How the items are laid out, as Archicad's Multiply's actions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Linear,
    Radial,
    Matrix,
    Path,
    Elevate,
}

impl Mode {
    pub const ALL: [Mode; 5] = [Mode::Linear, Mode::Radial, Mode::Matrix, Mode::Path, Mode::Elevate];

    fn label(self) -> &'static str {
        match self {
            Mode::Linear => msg!("Linear"),
            Mode::Radial => msg!("Radial"),
            Mode::Matrix => msg!("Matrix"),
            Mode::Path => msg!("Along Path"),
            Mode::Elevate => msg!("Elevate"),
        }
    }

    fn icon(self) -> Icon {
        match self {
            Mode::Linear => Icon::Array,
            Mode::Radial => Icon::ArrayRadial,
            Mode::Matrix => Icon::ArrayMatrix,
            Mode::Path => Icon::ArrayPath,
            Mode::Elevate => Icon::ArrayElevate,
        }
    }

    fn tip(self) -> &'static str {
        match self {
            Mode::Linear => msg!("Copies along a line: click a start point, then the second item or the last."),
            Mode::Radial => msg!("Copies round a centre: click the centre, then the angle's start and end."),
            Mode::Matrix => msg!("Copies in rows and columns: click a start, then along the columns, then along the rows."),
            Mode::Path => msg!("Copies along a wall, a grid, a line or a run: click it, each copy turned with it if you like."),
            Mode::Elevate => msg!("Copies stacked straight up, each the rise higher: no clicks."),
        }
    }
}

/// How far apart the items are, given as Archicad's Multiply gives it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Method {
    /// The number typed, the second item by the click: Revit's Move to 2nd.
    #[default]
    Increment,
    /// The number typed, the last item by the click: Revit's Move to Last.
    Distribute,
    /// The number typed, the click one space past the last.
    DistributeLess,
    /// The number typed, spread evenly between the two clicks with neither taken: a family's 3D parts alone, as a sash's bars.
    Between,
    /// The spacing typed, the number from how far the click is.
    Spread,
}

impl Method {
    pub const ALL: [Method; 4] = [Method::Increment, Method::Distribute, Method::DistributeLess, Method::Spread];
    /// What an array of a family's 3D parts offers.
    pub const SOLID: [Method; 5] = [Method::Increment, Method::Distribute, Method::DistributeLess, Method::Between, Method::Spread];

    /// The method an array of this fit was made by.
    pub(crate) fn of(fit: Fit) -> Method {
        match fit {
            Fit::Second => Method::Increment,
            Fit::Last => Method::Distribute,
            Fit::LastSpace => Method::DistributeLess,
            Fit::Between => Method::Between,
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Method::Increment => msg!("Increment"),
            Method::Distribute => msg!("Distribute"),
            Method::DistributeLess => msg!("Distribute −1"),
            Method::Between => msg!("Between"),
            Method::Spread => msg!("Spread"),
        }
    }

    fn sub(self) -> &'static str {
        match self {
            Method::Increment => msg!("Move to 2nd"),
            Method::Distribute => msg!("Move to Last"),
            Method::DistributeLess => msg!("One space past"),
            Method::Between => msg!("Ends left clear"),
            Method::Spread => msg!("Spacing fixed"),
        }
    }

    fn tip(self) -> &'static str {
        match self {
            Method::Increment => msg!("Type the number; the click is where the second item goes, and each next one as far on."),
            Method::Distribute => msg!("Type the number; the click is where the last goes, the rest spread between."),
            Method::DistributeLess => {
                msg!("Type the number; the click is one space past the last, so the items divide the distance into equal spaces.")
            }
            Method::Between => {
                msg!("Type the number; they stand evenly between the two clicks, none at either end, as a sash's bars between its stiles.")
            }
            Method::Spread => msg!("Type the spacing; the click says how far they reach, and as many go as fit."),
        }
    }

    pub(crate) fn fit(self) -> Fit {
        match self {
            Method::Increment | Method::Spread => Fit::Second,
            Method::Distribute => Fit::Last,
            Method::DistributeLess => Fit::LastSpace,
            Method::Between => Fit::Between,
        }
    }
}

/// Where Array is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    /// The dialog asks how.
    Choose,
    /// The first click: a linear array's or a matrix's start, a radial array's centre.
    First,
    /// The first point clicked; the next is the second item or the last (a radial array's angle starts there).
    Second(P2),
    /// Two points clicked: a matrix's rows, or a radial array's angle, by the next.
    Third(P2, P2),
    /// A path array: the line to follow, picked.
    Path,
    /// A path array by Increment: the line picked; the next click is the second item's place along it.
    Along(Id),
}

/// What the dialog holds: kept from one Array to the next, as Revit keeps its options.
pub(crate) struct Options {
    pub mode: Mode,
    pub method: Method,
    pub count: String,
    pub rows: String,
    pub spacing: String,
    pub angle: String,
    pub group: bool,
    pub rotate: bool,
    pub error: Option<String>,
    /// The project's units, which the spacing was typed in.
    pub units: bimcraft_core::units::Units,
    /// Where the cursor was on the board when the view last drew, snapped: what a length typed and Enter go toward.
    pub aim: std::cell::Cell<Option<P2>>,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            mode: Mode::Linear,
            method: Method::Increment,
            count: "3".into(),
            rows: "2".into(),
            spacing: String::new(),
            angle: String::new(),
            group: true,
            rotate: true,
            error: None,
            units: Default::default(),
            aim: std::cell::Cell::new(None),
        }
    }
}

/// What the dialog's fields come to.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Numbers {
    pub count: usize,
    pub rows: usize,
    pub spacing: Option<f64>,
    pub angle: Option<f64>,
}

/// The fields of `o` read, lengths in `units`: the numbers its layout and method need, or what is wrong with them.
pub(crate) fn numbers(o: &Options, units: bimcraft_core::units::Units) -> Result<Numbers, String> {
    let whole = |s: &str, least: usize| s.trim().parse::<usize>().ok().filter(|n| *n >= least && *n <= core_array::MAX_ITEMS);
    let spread = o.method == Method::Spread && o.mode != Mode::Elevate;
    let count = if spread {
        2
    } else {
        whole(&o.count, if o.method == Method::Between { 1 } else { 2 })
            .ok_or_else(|| tf(msg!("The number is 2 to {}, the original among them."), &[&core_array::MAX_ITEMS.to_string()]))?
    };
    let rows = if o.mode == Mode::Matrix && !spread {
        whole(&o.rows, 1).ok_or_else(|| t(msg!("The rows are a whole number, 1 or more.")).to_string())?
    } else {
        1
    };
    let spacing = match o.spacing.trim() {
        "" => None,
        s => Some(units.parse(s).filter(|d| d.is_finite() && d.abs() > TOL).ok_or_else(|| tf(msg!("`{}` is not a length"), &[s]))?),
    };
    let angle = match o.angle.trim().trim_end_matches('°') {
        "" => None,
        s => Some(
            s.replace(',', ".")
                .parse::<f64>()
                .ok()
                .filter(|a| a.is_finite() && a.abs() > 1e-6 && a.abs() <= 360.0)
                .ok_or_else(|| tf(msg!("`{}` is not an angle from -360 to 360"), &[s]))?,
        ),
    };
    match o.mode {
        Mode::Elevate if spacing.is_none() => return Err(t(msg!("Type the rise: how much higher each copy is.")).into()),
        Mode::Radial if spread && angle.is_none() => return Err(t(msg!("Type the angle between the items.")).into()),
        Mode::Linear | Mode::Matrix | Mode::Path if spread && spacing.is_none_or(|s| s <= 0.0) => {
            return Err(t(msg!("Type the spacing between the items.")).into());
        }
        _ => {}
    }
    if count.saturating_mul(rows) > core_array::MAX_ITEMS {
        return Err(tf(msg!("At most {} items in all."), &[&core_array::MAX_ITEMS.to_string()]));
    }
    Ok(Numbers { count, rows, spacing, angle })
}

/// The Array dialog's form: the layouts `modes` offers and the methods as drawn tiles, the fields they need, Group and
/// Associate, and what to click next. The project's Array and the Family Editor's share it.
pub(crate) fn form(ui: &mut Ui, o: &mut Options, modes: &[Mode], methods: &[Method]) {
    ui.label(RichText::new(t(msg!("Layout"))).strong());
    ui.horizontal(|ui| {
        for &mode in modes {
            if tile(ui, o.mode == mode, t(mode.label()), t(mode.tip()), vec2(36.0, 36.0), |p, r, ink| {
                crate::icons::paint(p, mode.icon(), r, ink)
            })
            .clicked()
            {
                o.mode = mode;
                o.error = None;
            }
        }
    });
    if o.mode != Mode::Elevate {
        ui.add_space(6.0);
        ui.label(RichText::new(t(msg!("Method"))).strong());
        ui.horizontal(|ui| {
            for &method in methods {
                let mode = o.mode;
                let label = format!("{}\n{}", t(method.label()), t(method.sub()));
                if tile(ui, o.method == method, label, t(method.tip()), vec2(70.0, 40.0), |p, r, ink| diagram(p, r, mode, method, ink))
                    .clicked()
                {
                    o.method = method;
                    o.error = None;
                }
            }
        });
    }
    ui.add_space(8.0);
    let spread = o.method == Method::Spread && o.mode != Mode::Elevate;
    egui::Grid::new("array-fields").num_columns(2).spacing(vec2(10.0, 6.0)).show(ui, |ui| {
        if !spread {
            let l = ui.label(t(msg!("Number:")));
            ui.add_sized(vec2(90.0, 20.0), TextEdit::singleline(&mut o.count).id(egui::Id::unique("array-count"))).labelled_by(l.id);
            ui.end_row();
        }
        if o.mode == Mode::Matrix && !spread {
            let l = ui.label(t(msg!("Rows:")));
            ui.add_sized(vec2(90.0, 20.0), TextEdit::singleline(&mut o.rows).id(egui::Id::unique("array-rows"))).labelled_by(l.id);
            ui.end_row();
        }
        let spacing = match (o.mode, spread) {
            (Mode::Elevate, _) => Some(msg!("Rise:")),
            (Mode::Radial, _) => None,
            (_, true) => Some(msg!("Spacing:")),
            _ => None,
        };
        if let Some(label) = spacing {
            let l = ui.label(t(label));
            ui.add_sized(vec2(90.0, 20.0), TextEdit::singleline(&mut o.spacing).id(egui::Id::unique("array-spacing"))).labelled_by(l.id);
            ui.end_row();
        }
        if o.mode == Mode::Radial {
            let label = match o.method {
                Method::Increment | Method::Spread => msg!("Angle between:"),
                Method::Distribute | Method::DistributeLess | Method::Between => msg!("Angle in all:"),
            };
            let l = ui.label(t(label));
            ui.add_sized(vec2(90.0, 20.0), TextEdit::singleline(&mut o.angle).id(egui::Id::unique("array-angle")).hint_text("°"))
                .labelled_by(l.id);
            ui.end_row();
        }
    });
    ui.add_space(4.0);
    // A family's 3D parts are always kept as an array.
    let solid = methods.contains(&Method::Between);
    if solid {
        o.group = true;
    }
    ui.add_enabled(!solid, egui::Checkbox::new(&mut o.group, t(msg!("Group and Associate")))).on_hover_text(t(msg!(
            "Each item a group of one type, kept as an array: select one to change the count on the plan, Edit Group changes them all. A door or a window is kept along its wall, a change to one a change to all."
        )));
    if o.mode == Mode::Path {
        ui.checkbox(&mut o.rotate, t(msg!("Rotate with Path")));
    }
    ui.add_space(4.0);
    let next = match (o.mode, o.method) {
        (Mode::Elevate, _) => msg!("OK makes the copies at once, each the rise above the one before."),
        (Mode::Radial, Method::Spread) => msg!("Then click the centre, the angle's start and how far the items reach."),
        (Mode::Radial, _) if !o.angle.trim().is_empty() => {
            msg!("Then click the centre: the angle typed turns the items from where they are.")
        }
        (Mode::Radial, _) => msg!("Then click the centre, the angle's start and its end."),
        (Mode::Matrix, _) => msg!("Then click a start point, a point along the columns, and one along the rows."),
        (Mode::Path, Method::Increment) => msg!("Then click the line to follow, and where the second item goes on it."),
        (Mode::Path, _) => msg!("Then click the line to follow: the items go along it from its end nearest the selection."),
        (Mode::Linear, Method::Between) => {
            msg!("The part belongs at the start. Then click where the reach starts, and where it ends.")
        }
        (Mode::Linear, _) => msg!("Then click a start point, and where the spacing reaches."),
    };
    ui.add(egui::Label::new(RichText::new(t(next)).weak()).wrap());
    if let Some(e) = &o.error {
        ui.add_space(4.0);
        ui.colored_label(pal().error, e);
    }
}

/// The direction `v` turns, degrees counter-clockwise from east.
pub(crate) fn heading(v: P2) -> f64 {
    v.1.atan2(v.0).to_degrees()
}

/// How many fit, `spacing` apart, in `reach`: the first and one for each spacing, at most the most an array holds.
pub(crate) fn fitting(reach: f64, spacing: f64) -> usize {
    if !(reach.is_finite() && spacing > 0.0) {
        return 1;
    }
    ((reach / spacing + 1e-6).floor() as usize + 1).min(core_array::MAX_ITEMS)
}

/// The plane Array's clicks are taken on, in its own across and up: a plan's (the model's x and y), a section's or an
/// elevation's drawing plane (along its line, and up), or a 3D view's work plane at whatever angle it lies.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Board {
    pub origin: [f64; 3],
    pub right: [f64; 3],
    pub up: [f64; 3],
    /// A plan's: points and steps are the model's x and y, as `array` takes them in plan.
    pub plan: bool,
    /// What it arrays is drawn in the view (a detail group's members): steps in the view's own terms, flat.
    pub detail: bool,
}

impl Board {
    fn plan() -> Board {
        Board { origin: [0.0; 3], right: [1.0, 0.0, 0.0], up: [0.0, 1.0, 0.0], plan: true, detail: false }
    }

    /// The point `q` of it, in the model.
    pub fn point(&self, q: P2) -> [f64; 3] {
        std::array::from_fn(|i| self.origin[i] + self.right[i] * q.0 + self.up[i] * q.1)
    }

    /// The step `v` along it, in the model.
    pub fn vector(&self, v: P2) -> [f64; 3] {
        std::array::from_fn(|i| self.right[i] * v.0 + self.up[i] * v.1)
    }

    /// Model point `p` on it, in its own terms.
    pub fn project(&self, p: [f64; 3]) -> P2 {
        let d: [f64; 3] = std::array::from_fn(|i| p[i] - self.origin[i]);
        let dot = |a: [f64; 3]| a[0] * d[0] + a[1] * d[1] + a[2] * d[2];
        P2(dot(self.right), dot(self.up))
    }

    /// The way it faces: what a radial array on it turns round, counter-clockwise as it is seen.
    pub fn normal(&self) -> [f64; 3] {
        let (a, b) = (self.right, self.up);
        [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
    }

    /// Whether points on it are given as the model's plan points or the view's: a plan, or what a view draws.
    fn flat(&self) -> bool {
        self.plan || self.detail
    }

    /// `q` of it where `array` takes a point: in plan or in the view as given, else in space.
    fn at(&self, q: P2) -> Value {
        if self.flat() {
            return json!([q.0, q.1]);
        }
        json!(self.point(q).map(|v| (v * 1e3).round() / 1e3 + 0.0))
    }

    /// Step `v` of it as `array` takes one.
    fn by(&self, v: P2) -> Value {
        if self.flat() {
            return json!([v.0, v.1]);
        }
        json!(self.vector(v).map(|v| (v * 1e3).round() / 1e3 + 0.0))
    }

    /// `q` of it in plan: where a path in plan is met.
    fn plan_at(&self, q: P2) -> P2 {
        if self.flat() {
            return q;
        }
        let p = self.point(q);
        P2(p[0], p[1])
    }
}

/// What a click would make now: the array as the core lays it out, the `array` it runs, and, where the items ran out of
/// their path, their turn or their wall, how many were asked for (the count is then as many as fit).
#[derive(Clone, Debug)]
pub(crate) struct Preview {
    pub layout: Layout,
    pub params: Value,
    pub asked: Option<usize>,
}

impl Preview {
    /// What the preview says beside the cursor.
    pub fn words(&self) -> String {
        let n = self.layout.items().to_string();
        match self.asked {
            Some(asked) => tf(msg!("{} of {} fit"), &[&n, &asked.to_string()]),
            None => tf(msg!("{} items"), &[&n]),
        }
    }
}

/// What a point snaps to in the 3D view: the point, and the edge it is on (none for a corner).
pub(crate) type Snap3 = ([f64; 3], Option<[[f64; 3]; 2]>);

/// How many boxes of the selection a section's or the 3D view's preview draws for each item.
const ARRAY_BOXES: usize = 64;

/// Model point `q` taken by item motion `r`: turned and moved in plan, and raised.
pub(crate) fn moved3(r: &core_array::Rigid, q: [f64; 3]) -> [f64; 3] {
    let p = r.map(P2(q[0], q[1]));
    [p.0, p.1, q[2] + r.rise]
}

impl BimApp {
    /// Why Array can't start here with this selection, as the status says it; None when it can.
    pub(crate) fn array_refused(&self) -> Option<String> {
        if !matches!(self.sheet, Sheet::Plan(_) | Sheet::Ceiling(_) | Sheet::Section(_) | Sheet::View3D) {
            return Some(t(msg!("Array works in plans, ceiling plans, sections, elevations and the 3D view")).into());
        }
        if self.selection.is_empty() {
            return Some(t(msg!("select what to array first")).into());
        }
        None
    }

    /// Whether what is selected is drawn in its view: a detail group's members (notes, lines, symbols), not the model's.
    fn array_detail(&self) -> bool {
        let m = &self.session.model;
        bimcraft_core::groups::kind_of_all(m, &bimcraft_core::groups::with_members(m, &self.selection))
            .is_ok_and(|k| k == bimcraft_core::groups::Kind::Detail)
            || self.selection.iter().all(|id| matches!(m.elements.get(*id), Some(bimcraft_core::model::Element::DetailGroup(_))))
    }

    /// The plane Array's clicks are on in the view shown: the plan, the section's drawing plane, the 3D view's work plane.
    pub(crate) fn array_board(&self) -> Option<Board> {
        let m = &self.session.model;
        let detail = self.array_detail();
        match self.sheet {
            Sheet::Plan(_) | Sheet::Ceiling(_) => Some(Board { detail, ..Board::plan() }),
            Sheet::Section(id) => {
                let d = bimcraft_core::drawing_plane::DrawingPlane::of(m, id)?;
                Some(Board { origin: d.origin, right: d.right, up: d.up, plan: false, detail })
            }
            Sheet::View3D => {
                let f = m.work_plane(self.active_3d()).resolve(m).ok()?;
                let (right, up) = f.axes();
                Some(Board { origin: f.origin, right, up, plan: false, detail: false })
            }
            _ => None,
        }
    }

    /// The dialog's fields read: the numbers it needs for its layout and method, or what is wrong with them.
    pub(crate) fn array_numbers(&self) -> Result<Numbers, String> {
        numbers(&self.arraying, self.session.model.units)
    }

    /// The Array dialog, while it asks.
    pub(crate) fn array_window(&mut self, ctx: &Context) {
        if self.tool != Tool::Array(Step::Choose) {
            return;
        }
        let (mut ok, mut cancel) = (false, false);
        let o = &mut self.arraying;
        let r = Modal::new(egui::Id::unique("array-how"), t("Array")).icon(crate::icons::Icon::Array).width(470.0).show(ctx, |ui| {
            crate::popup::body(ui, |ui| form(ui, o, &Mode::ALL, &Method::ALL));
            crate::popup::footer(ui, |ui| {
                ui.with_layout(UiLayout::right_to_left(Align::Min), |ui| {
                    cancel = ui.button(t("Cancel")).clicked();
                    ok |= ui.add(crate::popup::primary(t("OK"))).clicked();
                });
            });
        });
        if cancel || r.should_close() {
            self.arraying.error = None;
            self.tool = Tool::Modify;
            return;
        }
        if !ok {
            return;
        }
        let n = match self.array_numbers() {
            Ok(n) => n,
            Err(e) => {
                self.arraying.error = Some(e);
                return;
            }
        };
        self.arraying.error = None;
        match self.arraying.mode {
            Mode::Elevate => {
                let ids = self.selection.clone();
                let rise = n.spacing.unwrap_or_default();
                let group = self.arraying.group;
                if let Some(r) = self.run("array", json!({"ids": ids, "kind": "elevate", "count": n.count, "rise": rise, "group": group})) {
                    self.array_made(&r);
                }
            }
            Mode::Path => self.tool = Tool::Array(Step::Path),
            _ => self.tool = Tool::Array(Step::First),
        }
    }

    /// The path `id` gives, from its end nearer the selection: in plan, or in the view for what a view draws.
    pub(crate) fn array_path(&self, id: Id) -> Option<Curve> {
        let m = &self.session.model;
        let c = core_array::line_of(m, id)?;
        let with = bimcraft_core::groups::with_members(m, &self.selection);
        let middle = bimcraft_core::groups::middle(m, &with).unwrap_or(c.start());
        Some(if c.end().dist(middle) < c.start().dist(middle) && !c.is_closed() { c.reversed() } else { c })
    }

    /// The `array` a click at `at` on `board` would run now (on `hovered`, for a path); None while more clicks are to come.
    fn array_params(&self, board: &Board, at: P2, hovered: Option<Id>) -> Option<Value> {
        let Tool::Array(step) = self.tool else { return None };
        let n = self.array_numbers().ok()?;
        let o = &self.arraying;
        let spread = o.method == Method::Spread;
        // A ceiling plan takes no detail group: what it draws is copied as it is.
        let group = o.group && !(board.detail && matches!(self.sheet, Sheet::Ceiling(_)));
        let mut p = json!({"ids": self.selection, "fit": o.method.fit().name(), "group": group, "count": n.count});
        let count = |reach: f64, s: f64| fitting(reach, s);
        match (o.mode, step) {
            (Mode::Linear, Step::Second(start)) | (Mode::Matrix, Step::Second(start)) => {
                let v = at - start;
                if v.length() <= TOL {
                    return None;
                }
                p["kind"] = json!(if o.mode == Mode::Matrix { "matrix" } else { "linear" });
                p["to"] = board.by(v);
                if spread {
                    let s = n.spacing?.abs();
                    p["count"] = json!(count(v.length(), s));
                    p["to"] = board.by(v.unit() * s);
                    p["fit"] = json!(Fit::Second.name());
                }
                // A matrix shows its columns only, until the rows are clicked.
            }
            (Mode::Matrix, Step::Third(start, second)) => {
                let (v, w) = (second - start, at - start);
                if w.length() <= TOL || v.unit().cross(w.unit()).abs() < 1e-3 {
                    return None;
                }
                p["kind"] = json!("matrix");
                (p["to"], p["to2"], p["rows"]) = (board.by(v), board.by(w), json!(n.rows));
                if spread {
                    let s = n.spacing?.abs();
                    (p["count"], p["rows"]) = (json!(count(v.length(), s)), json!(count(w.length(), s)));
                    (p["to"], p["to2"], p["fit"]) = (board.by(v.unit() * s), board.by(w.unit() * s), json!(Fit::Second.name()));
                }
            }
            (Mode::Radial, Step::First) if !spread && n.angle.is_some() => {
                (p["kind"], p["centre"], p["angle"]) = (json!("radial"), board.at(at), json!(n.angle?));
            }
            (Mode::Radial, Step::Third(centre, from)) => {
                let raw = heading(at - centre) - heading(from - centre);
                let sweep = (raw + 540.0).rem_euclid(360.0) - 180.0;
                if sweep.abs() < 1e-3 {
                    return None;
                }
                (p["kind"], p["centre"], p["angle"]) = (json!("radial"), board.at(centre), json!((sweep * 1e6).round() / 1e6));
                if spread {
                    let step = n.angle?.abs();
                    p["count"] = json!(count(sweep.abs(), step));
                    (p["angle"], p["fit"]) = (json!(step * sweep.signum()), json!(Fit::Second.name()));
                }
            }
            (Mode::Path, Step::Path) | (Mode::Path, Step::Along(_)) => {
                let id = match step {
                    Step::Along(id) => id,
                    _ => hovered?,
                };
                let c = self.array_path(id)?;
                p["kind"] = json!("path");
                p["rotate"] = json!(o.rotate);
                p["path"] = serde_json::to_value(Fields::of(&c)).ok()?;
                match (o.method, step) {
                    (Method::Increment, Step::Path) => return None,
                    (Method::Increment, _) => {
                        let (t, _) = c.nearest(board.plan_at(at));
                        let along = c.split(t).map_or(0.0, |(head, _)| head.length());
                        if along <= TOL {
                            return None;
                        }
                        p["spacing"] = json!((along * 1e3).round() / 1e3);
                    }
                    (Method::Spread, _) => {
                        let s = n.spacing?.abs();
                        (p["count"], p["spacing"], p["fit"]) = (json!(count(c.length(), s)), json!(s), json!(Fit::Second.name()));
                    }
                    _ => {}
                }
            }
            _ => return None,
        }
        if p["count"].as_u64().is_some_and(|c| c < 2) {
            return None;
        }
        // Round an axis square to the board: up in a plan, across an elevation, out of a tilted work plane.
        if p["kind"] == "radial" && !board.flat() {
            p["axis"] = json!(board.normal());
        }
        Some(p)
    }

    /// What a click at `at` on the view's board would make now, as the core lays it out (on `hovered`, for a path): the
    /// count made as many as fit where the items would run out of their path, their turn or their wall. None while more
    /// clicks are to come, or when the click gives no layout.
    pub(crate) fn array_preview(&self, at: P2, hovered: Option<Id>) -> Option<Preview> {
        let board = self.array_board()?;
        let mut params = self.array_params(&board, at, hovered)?;
        let m = &self.session.model;
        match core_array::plan(m, &params) {
            Ok(layout) => Some(Preview { layout, params, asked: None }),
            // Run out: as many as fit, found by halving.
            Err(e) if e.contains(" fit") => {
                let asked = params["count"].as_u64().and_then(|n| usize::try_from(n).ok())?;
                let (mut lo, mut hi) = (1, asked);
                while hi - lo > 1 {
                    let mid = (lo + hi) / 2;
                    params["count"] = json!(mid);
                    if core_array::plan(m, &params).is_ok() { lo = mid } else { hi = mid }
                }
                if lo < 2 {
                    return None;
                }
                params["count"] = json!(lo);
                let layout = core_array::plan(m, &params).ok()?;
                Some(Preview { layout, params, asked: Some(asked) })
            }
            Err(_) => None,
        }
    }

    /// The edges of the boxes round the selection, each item's as the preview would move it there: what a section or the 3D
    /// view draws of an array before it is made (a plan draws the items' own lines).
    pub(crate) fn array_edges(&self, pv: &Preview) -> Vec<[[f64; 3]; 2]> {
        let m = &self.session.model;
        let boxes: Vec<_> = core_array::boxes(m, &self.selection).into_iter().take(ARRAY_BOXES).collect();
        let edges: Vec<[[f64; 3]; 2]> = boxes.into_iter().flat_map(bimcraft_core::view3d::box_edges).collect();
        let n = pv.layout.items().min(crate::canvas::ARRAY_GHOSTS);
        (1..n)
            .flat_map(|i| {
                let r = core_array::shown_motion(m, &pv.layout, i);
                edges.iter().map(move |[a, b]| [moved3(&r, *a), moved3(&r, *b)])
            })
            .collect()
    }

    /// Array in the 3D view: the cursor (`aim`: its pixel, and the corner or edge it snaps to) taken onto the active work plane,
    /// at whatever angle it lies; the outlines of the items where they would go; a click the next step.
    pub(crate) fn array_3d(
        &mut self,
        p: &Painter,
        cam: &bimcraft_core::view3d::Camera,
        aim: (Option<(f64, f64)>, Option<Snap3>),
        under: Option<Id>,
        click: bool,
        screen: &dyn Fn([f64; 3]) -> Pos2,
    ) {
        let (at, snapped) = aim;
        let (Tool::Array(step), Some(board)) = (self.tool.clone(), self.array_board()) else { return };
        if step == Step::Choose {
            return;
        }
        // A corner or an edge seen near the cursor, taken straight onto the plane; else where the cursor's ray meets it.
        let picking = matches!(step, Step::Path | Step::Along(_));
        let snapped = snapped.filter(|_| !picking && at.is_some());
        let q = match snapped {
            Some((s, _)) => Some(board.project(s)).map(|q| P2((q.0 * 1e3).round() / 1e3 + 0.0, (q.1 * 1e3).round() / 1e3 + 0.0)),
            None => at
                .and_then(|at| cam.on(at, board.origin, board.normal()))
                .map(|q| board.project(q))
                .map(|q| P2(q.0.round() + 0.0, q.1.round() + 0.0)),
        };
        let stroke = Stroke::new(1.5, pal().accent);
        if let Some((s, edge)) = snapped {
            if let Some([a, b]) = edge {
                p.line_segment([screen(a), screen(b)], Stroke::new(3.0, pal().accent));
            }
            let c = screen(s);
            if c.is_finite() {
                p.circle_stroke(c, 5.0, stroke);
            }
        }
        let q = q.map(|q| self.array_aimed(q));
        if let Some(q) = q {
            let c = screen(board.point(q));
            if c.is_finite() {
                let diamond = [vec2(0.0, -6.0), vec2(6.0, 0.0), vec2(0.0, 6.0), vec2(-6.0, 0.0)].map(|d| c + d).to_vec();
                p.add(egui::Shape::closed_line(diamond, stroke));
                for a in Self::array_from(step).into_iter().chain(match step {
                    Step::Third(_, b) => Some(b),
                    _ => None,
                }) {
                    let f = screen(board.point(a));
                    if f.is_finite() {
                        p.line_segment([f, c], Stroke::new(1.0, pal().accent));
                    }
                }
                if let Some(pv) = self.array_preview(q, under) {
                    for [a, b] in self.array_edges(&pv) {
                        let (a, b) = (screen(a), screen(b));
                        if a.is_finite() && b.is_finite() {
                            p.line_segment([a, b], Stroke::new(1.0, pal().accent));
                        }
                    }
                    crate::canvas::tag(p, c + vec2(12.0, -12.0), Align2::LEFT_BOTTOM, self.array_words(&pv));
                }
            }
        }
        if click {
            match q {
                Some(q) => self.array_point(q, under),
                None => {
                    self.status = Status {
                        text: t(msg!("Point at the work plane: Array takes its points on it")).into(),
                        error: true,
                        folders: Vec::new(),
                    }
                }
            }
        }
    }

    /// A point picked while Array is on, on the view's board, snapped (and the element under it, for a path).
    pub(crate) fn array_point(&mut self, at: P2, hovered: Option<Id>) {
        let Tool::Array(step) = self.tool else { return };
        // A matrix's second click shows its first row; the third, across it, makes the rows.
        let more = self.arraying.mode == Mode::Matrix && matches!(step, Step::Second(_));
        if !more && let Some(pv) = self.array_preview(at, hovered) {
            if let Some(r) = self.run("array", pv.params.clone()) {
                self.array_made(&r);
                if let Some(asked) = pv.asked {
                    self.status = Status {
                        text: tf(
                            msg!("{} of the {} asked for fit: the rest would run past the end"),
                            &[&pv.layout.count.to_string(), &asked.to_string()],
                        ),
                        error: false,
                        folders: Vec::new(),
                    };
                }
            }
            return;
        }
        let mode = self.arraying.mode;
        // Along a path in a section or an elevation: only what the view draws follows a line drawn in it.
        if mode == Mode::Path && step == Step::Path && matches!(self.sheet, Sheet::Section(_)) && !self.array_detail() {
            self.status = Status {
                text: t(msg!("Along Path follows a line in plan: pick it in a plan or in the 3D view")).into(),
                error: true,
                folders: Vec::new(),
            };
            return;
        }
        self.tool = Tool::Array(match (mode, step) {
            (Mode::Linear | Mode::Matrix | Mode::Radial, Step::First) => Step::Second(at),
            (Mode::Matrix | Mode::Radial, Step::Second(a)) if a.dist(at) > TOL => Step::Third(a, at),
            (Mode::Path, Step::Path) => match hovered.filter(|id| self.array_path(*id).is_some()) {
                Some(id) => Step::Along(id),
                None => {
                    self.status = Status {
                        text: t(msg!(
                            "Click a wall, a grid, a reference plane, a line (a polyline, an arc or a spline) or a run to follow"
                        ))
                        .into(),
                        error: true,
                        folders: Vec::new(),
                    };
                    Step::Path
                }
            },
            (_, s) => s,
        });
    }

    /// After `array` ran: back to Modify, the array's groups (or the copies) selected, so its count shows to change.
    fn array_made(&mut self, r: &Value) {
        self.tool = Tool::Modify;
        let kept = r["groups"].as_array().or(r["items"].as_array());
        let picked: Vec<Id> = kept.or(r["ids"].as_array()).into_iter().flatten().filter_map(Value::as_u64).collect();
        if let Some(&first) = picked.first() {
            // One item of a kept array: its count and grip show at once.
            self.selection = if kept.is_some() { vec![first] } else { picked };
        }
    }

    /// The prompt for each step.
    pub(crate) fn array_prompt(&self, step: Step) -> &'static str {
        let o = &self.arraying;
        match (o.mode, step) {
            (_, Step::Choose) => msg!("Array: choose the layout and the method, then OK."),
            (Mode::Radial, Step::First) => msg!("Click the centre the items turn round. Esc cancels."),
            (Mode::Radial, Step::Second(_)) => msg!("Click the start of the angle. Esc cancels."),
            (Mode::Radial, Step::Third(..)) => msg!("Click the end of the angle: the items turn that far. Esc cancels."),
            (Mode::Matrix, Step::Third(..)) => msg!("Click along the rows: how far apart they are. Esc cancels."),
            (_, Step::First) => msg!("Click the start point. Esc cancels."),
            (_, Step::Second(_)) if o.method == Method::Increment => msg!("Click where the second item goes. Esc cancels."),
            (_, Step::Second(_)) if o.method == Method::Spread => msg!("Click how far the items reach: as many go as fit. Esc cancels."),
            (_, Step::Second(_)) => msg!("Click where the last item goes. Esc cancels."),
            (_, Step::Third(..)) => msg!("Click the next point. Esc cancels."),
            (_, Step::Path) => {
                msg!("Click a wall, a grid, a reference plane, a line (a polyline, an arc or a spline) or a run to follow. Esc cancels.")
            }
            (_, Step::Along(_)) => msg!("Click where the second item goes along the path. Esc cancels."),
        }
    }

    /// Where the next point goes with the cursor at `q` on the board: `q`, else, while a length is typed (and after Tab an
    /// angle), that far from the point before toward the cursor, as a wall's length is typed. Kept as the view's aim.
    pub(crate) fn array_aimed(&self, q: P2) -> P2 {
        self.arraying.aim.set(Some(q));
        match self.tool {
            Tool::Array(step) if Self::array_from(step).is_some() => self.typed_end(&[], q),
            _ => q,
        }
    }

    /// What the preview says by the cursor: how many items, and the length typed, which Enter takes.
    pub(crate) fn array_words(&self, pv: &Preview) -> String {
        let typed = self.typed_texts();
        match (typed.0.is_empty(), typed.1.is_empty()) {
            (true, true) => pv.words(),
            (false, true) => format!("{} · {} (Enter)", pv.words(), typed.0),
            (true, false) => format!("{} · {}° (Enter)", pv.words(), typed.1),
            (false, false) => format!("{} · {} {}° (Enter)", pv.words(), typed.0, typed.1),
        }
    }

    /// Enter with a length typed while Array is on: the next point that far toward where the cursor was, in any view.
    /// False when Array has no point to measure from.
    pub(crate) fn array_enter(&mut self) -> bool {
        let Tool::Array(step) = self.tool else { return false };
        let (Some(base), Some(aim)) = (Self::array_from(step), self.arraying.aim.get()) else { return false };
        let (len, ang) = (self.typed_texts().0.to_string(), self.typed_texts().1.to_string());
        let at = self.typed_end(&[], aim);
        self.clear_typed();
        let length = self.session.model.units.parse(&len);
        if !len.is_empty() && length.is_none_or(|l| !(l.is_finite() && l > 0.0 && l <= bimcraft_core::model::MAX_COORD)) {
            self.status = Status { text: tf("`{}` is not a length", &[&len]), error: true, folders: Vec::new() };
            return true;
        }
        if !ang.is_empty() && at == aim {
            self.status = Status { text: tf("`{}` is not an angle", &[&ang]), error: true, folders: Vec::new() };
            return true;
        }
        if at.dist(base) <= TOL {
            self.status = Status {
                text: t(msg!("Point the cursor the way the items go, then press Enter")).into(),
                error: true,
                folders: Vec::new(),
            };
            return true;
        }
        self.array_point(P2((at.0 * 1e3).round() / 1e3 + 0.0, (at.1 * 1e3).round() / 1e3 + 0.0), None);
        true
    }

    /// The point a step's line is drawn from, for snapping and guides.
    pub(crate) fn array_from(step: Step) -> Option<P2> {
        match step {
            Step::Second(a) | Step::Third(a, _) => Some(a),
            _ => None,
        }
    }

    /// The Properties of the array the selected group is an item of: its count, rows, what its spacing measures to, its
    /// spacing or angle, and Dissolve; each change one `edit_array`.
    pub(crate) fn array_panel(&mut self, ui: &mut Ui, model: &bimcraft_core::model::Model, id: Id) {
        let Some(aid) = core_array::of_group(model, id) else { return };
        let Some(a) = core_array::get(model, aid).cloned() else { return };
        let group = msg!("Array");
        let open = !self.collapsed.contains(group);
        if crate::properties::group_header(ui, t(group), open) && !self.collapsed.remove(group) {
            self.collapsed.insert(group);
        }
        if !open {
            return;
        }
        let mut edit: Option<Value> = None;
        crate::properties::grid(ui, ("array", aid), |ui| {
            ui.label(t(msg!("Layout")));
            ui.label(t(match a.kind {
                Kind::Linear => msg!("Linear"),
                Kind::Radial => msg!("Radial"),
                Kind::Matrix => msg!("Matrix"),
                Kind::Path => msg!("Along Path"),
            }));
            ui.end_row();
            let mut count = a.count;
            ui.label(t(msg!("Number")));
            if ui.add(egui::DragValue::new(&mut count).range(2..=core_array::MAX_ITEMS)).changed() && count != a.count {
                edit = Some(json!({"id": aid, "count": count}));
            }
            ui.end_row();
            if a.kind == Kind::Matrix {
                let mut rows = a.rows;
                ui.label(t(msg!("Rows")));
                if ui.add(egui::DragValue::new(&mut rows).range(1..=core_array::MAX_ITEMS)).changed() && rows != a.rows {
                    edit = Some(json!({"id": aid, "rows": rows}));
                }
                ui.end_row();
            }
            ui.label(t(msg!("Move To")));
            let mut fit = a.fit;
            egui::ComboBox::from_id_salt(("array-fit", aid)).selected_text(t(fit_label(fit))).show_ui(ui, |ui| {
                for f in [Fit::Second, Fit::Last, Fit::LastSpace] {
                    ui.selectable_value(&mut fit, f, t(fit_label(f)));
                }
            });
            if fit != a.fit {
                // The items stay where they are: the reach measured to the new fit.
                let spaces = |f: Fit| match f {
                    Fit::Second => 1.0,
                    Fit::Last => (a.count - 1) as f64,
                    Fit::LastSpace => a.count as f64,
                    // A family's alone, and offered by none of the list above.
                    Fit::Between => (a.count + 1) as f64,
                };
                let k = spaces(fit) / spaces(a.fit);
                edit = Some(match a.kind {
                    Kind::Radial => json!({"id": aid, "fit": fit.name(), "angle": (a.angle * k * 1e6).round() / 1e6}),
                    Kind::Path => json!({"id": aid, "fit": fit.name(), "spacing": a.path_step()}),
                    _ => json!({"id": aid, "fit": fit.name(), "to": [a.to.0 * k, a.to.1 * k], "to2": [a.to2.0 * k, a.to2.1 * k]}),
                });
            }
            ui.end_row();
            match a.kind {
                Kind::Radial => {
                    ui.label(t(msg!("Angle Between")));
                    let mut step = a.angle_step();
                    if ui.add(egui::DragValue::new(&mut step).speed(0.5).suffix("°").range(-360.0..=360.0)).changed() && step.abs() > 1e-3
                    {
                        let spaces = a.angle / a.angle_step();
                        edit = Some(json!({"id": aid, "angle": step * spaces}));
                    }
                    ui.end_row();
                }
                _ => {
                    let l = ui.label(t(msg!("Spacing")));
                    let step = match a.kind {
                        Kind::Path => a.path_step(),
                        _ => a.step().length(),
                    };
                    // Kept as typed until Enter or a click away: the model's spacing, shown anew each frame, would undo it.
                    let typed = self.field(ui, aid, "array-spacing", model.field(step), l.id, "");
                    if let Some(s) =
                        typed.and_then(|text| model.units.parse(&text)).filter(|s| s.is_finite() && *s > TOL && (*s - step).abs() > 1e-6)
                    {
                        edit = Some(match a.kind {
                            Kind::Path => json!({"id": aid, "fit": "second", "spacing": s}),
                            _ => {
                                let v = a.to * (s / step);
                                json!({"id": aid, "to": [v.0, v.1]})
                            }
                        });
                    }
                    ui.end_row();
                }
            }
            if a.kind == Kind::Path {
                let mut rotate = a.rotate;
                ui.label(t(msg!("Rotate with Path")));
                if ui.checkbox(&mut rotate, "").changed() {
                    edit = Some(json!({"id": aid, "rotate": rotate}));
                }
                ui.end_row();
            }
        });
        ui.horizontal(|ui| {
            if ui.button(t(msg!("Select All Items"))).clicked() {
                self.selection = a.members.iter().filter_map(|g| model.elements.id(*g)).collect();
            }
            if ui
                .button(t(msg!("Dissolve Array")))
                .on_hover_text(t(msg!("The array goes: its groups stay where they are, each on its own.")))
                .clicked()
            {
                edit = Some(json!({"id": aid, "dissolve": true}));
            }
        });
        ui.add_space(4.0);
        if let Some(p) = edit {
            self.run("edit_array", p);
        }
    }
}

pub(crate) fn fit_label(f: Fit) -> &'static str {
    match f {
        Fit::Second => msg!("2nd"),
        Fit::Last => msg!("Last"),
        Fit::LastSpace => msg!("Last −1"),
        Fit::Between => msg!("Between Ends"),
    }
}

/// A tile of the dialog: a drawing over its label, lit when chosen; clicked, it's chosen.
fn tile(
    ui: &mut Ui,
    on: bool,
    label: impl Into<String>,
    tip: &str,
    art: egui::Vec2,
    draw: impl FnOnce(&Painter, Rect, Color32),
) -> egui::Response {
    let label = label.into();
    // A method's has two lines of words, a little wider.
    let width = if art.x > 60.0 { 92.0 } else { 84.0 };
    let (r, response) = ui.allocate_exact_size(vec2(width, 86.0), Sense::click());
    let name = label.lines().next().unwrap_or_default().to_string();
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, name.clone()));
    let p = ui.painter_at(r);
    let fill = if on {
        pal().select_fill
    } else if response.hovered() {
        pal().hover_fill
    } else {
        pal().control
    };
    p.rect_filled(r, 6.0, fill);
    p.rect_stroke(r, 6.0, Stroke::new(if on { 1.5 } else { 1.0 }, if on { pal().accent } else { pal().border }), StrokeKind::Inside);
    let ink = if on { pal().accent_ink } else { pal().icon };
    draw(&p, Rect::from_center_size(pos2(r.center().x, r.top() + 28.0), art), ink);
    p.text(
        pos2(r.center().x, r.top() + 58.0),
        egui::Align2::CENTER_TOP,
        label,
        egui::FontId::proportional(11.0),
        if on { pal().text } else { pal().muted },
    );
    response.on_hover_text(tip)
}

/// A method's little drawing in `r`: four items along a line (round an arc for a radial array) and, in the accent, what
/// the click measures: to the second, to the last, to one space past it, between two ends, or the typed spacing and how far they reach.
fn diagram(p: &Painter, r: Rect, mode: Mode, method: Method, ink: Color32) {
    let accent = pal().accent;
    let radial = mode == Mode::Radial;
    let n = if matches!(method, Method::DistributeLess | Method::Between) { 5 } else { 4 };
    let at = |k: f32| -> Pos2 {
        if radial {
            // An arc over a centre below the middle.
            let c = pos2(r.center().x, r.bottom() + 2.0);
            let a = (200.0 + 140.0 * k / 4.0f32).to_radians();
            c + vec2(a.cos(), a.sin()) * (r.width() * 0.5)
        } else {
            pos2(r.left() + 5.0 + (r.width() - 10.0) * k / 4.0, r.center().y - 5.0)
        }
    };
    let side = 9.0;
    for k in 0..n {
        let q = at(k as f32);
        let b = Rect::from_center_size(q, vec2(side, side));
        let ghost = method == Method::DistributeLess && k == n - 1 || method == Method::Between && (k == 0 || k == n - 1);
        if ghost {
            dashed_rect(p, b, Stroke::new(1.0, ink));
        } else {
            p.rect_filled(b, 1.5, if k == 0 { ink.gamma_multiply(0.55) } else { Color32::TRANSPARENT });
            p.rect_stroke(b, 1.5, Stroke::new(1.0, ink), StrokeKind::Middle);
        }
    }
    // The measure: a line under the items (in toward the centre, round the arc) between two of them.
    let (from, to) = match method {
        Method::Increment | Method::Spread => (0.0, 1.0),
        Method::Distribute => (0.0, 3.0),
        Method::DistributeLess | Method::Between => (0.0, 4.0),
    };
    let under = |k: f32| -> Pos2 {
        if radial {
            let c = pos2(r.center().x, r.bottom() + 2.0);
            let q = at(k);
            c + (q - c) * 0.7
        } else {
            at(k) + vec2(0.0, 12.0)
        }
    };
    let steps = 12;
    let line: Vec<Pos2> = (0..=steps).map(|i| under(from + (to - from) * i as f32 / steps as f32)).collect();
    let stroke = Stroke::new(1.5, accent);
    p.add(egui::Shape::line(line, stroke));
    for k in [from, to] {
        let q = under(k);
        let dir = if radial { (at(k) - q).normalized() } else { vec2(0.0, -1.0) };
        p.line_segment([q - dir * 3.0, q + dir * 3.0], stroke);
    }
    if method == Method::Spread {
        // The spacing typed, kept; an arrow on past the last: how far is the click's.
        let q = under(0.5);
        p.circle_filled(q, 2.0, accent);
        let (a, b) = (under(1.6), under(3.4));
        p.line_segment([a, b], Stroke::new(1.0, ink));
        let d = (b - a).normalized();
        let perp = vec2(-d.y, d.x);
        p.line_segment([b, b - d * 4.0 + perp * 2.5], Stroke::new(1.0, ink));
        p.line_segment([b, b - d * 4.0 - perp * 2.5], Stroke::new(1.0, ink));
    }
}

fn dashed_rect(p: &Painter, r: Rect, stroke: Stroke) {
    let c = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()];
    for i in 0..4 {
        p.extend(egui::Shape::dashed_line(&[c[i], c[(i + 1) % 4]], stroke, 1.5, 1.5));
    }
}

impl BimApp {
    /// The selected group's array on the plan, as Revit shows one: the dashed line through its items, a dot at each, its
    /// count past the last (a click types a new one; a matrix's rows too) and the grip at the item its spacing measures to.
    /// While the grip is dragged, the items as they would stand.
    pub(crate) fn array_controls(
        &mut self,
        ui: &mut Ui,
        m: &bimcraft_core::model::Model,
        v: &bimcraft_core::render::View,
        rect: Rect,
        id: Id,
    ) {
        let Some(c) = core_array::controls(m, id) else { return };
        let screen = |q: P2| {
            let (x, y) = v.px(q);
            rect.min + vec2(x, y)
        };
        let p = ui.painter_at(rect);
        let accent = pal().accent;
        let thin = Stroke::new(1.0, accent);
        let line: Vec<Pos2> = c.line.iter().map(|q| screen(*q)).collect();
        for w in line.windows(2) {
            p.extend(egui::Shape::dashed_line(w, thin, 6.0, 4.0));
        }
        if let Some(centre) = c.centre {
            let o = screen(centre);
            p.line_segment([o - vec2(6.0, 0.0), o + vec2(6.0, 0.0)], thin);
            p.line_segment([o - vec2(0.0, 6.0), o + vec2(0.0, 6.0)], thin);
        }
        // While the grip is held: where the items would go, and the dots there.
        let live = (self.array_grip == Some(id))
            .then(|| ui.input(|i| i.pointer.latest_pos()))
            .flatten()
            .and_then(|q| core_array::dragged(m, id, v.mm((q.x - rect.min.x, q.y - rect.min.y))));
        let origins: Vec<P2> = match &live {
            Some((a, _)) => (0..a.items()).map(|i| a.placement(i).0).collect(),
            None => c.origins.clone(),
        };
        for (i, o) in origins.iter().enumerate() {
            let s = screen(*o);
            let live_member = core_array::get(m, id).and_then(|a| a.members.get(i)).is_some_and(|g| m.elements.id(*g).is_some());
            if live_member {
                p.circle_filled(s, 2.5, accent);
            } else {
                p.circle_stroke(s, 3.0, thin);
            }
        }
        if let Some((a, _)) = &live {
            let row: Vec<Pos2> = (0..a.count).map(|i| screen(a.placement(i).0)).collect();
            p.add(egui::Shape::line(row, Stroke::new(1.5, accent)));
        }
        let grip = screen(live.as_ref().map_or(c.grip, |(a, _)| a.placement(c.grip_item).0));
        let r = Rect::from_center_size(grip, vec2(10.0, 10.0));
        let held = self.array_grip == Some(id);
        p.rect_filled(r, 1.0, if held { accent } else { crate::style::canvas_pal().surface });
        p.rect_stroke(r, 1.0, Stroke::new(1.5, accent), StrokeKind::Middle);
        if ui.input(|i| i.pointer.hover_pos()).is_some_and(|h| h.distance(grip) <= GRIP) {
            self.over_dimension_control = true;
        }
        let look = crate::canvas::NumberInk { size: 13.0, color: accent };
        let count = live.as_ref().map_or(c.count, |(a, _)| a.count).to_string();
        let at = Rect::from_center_size(screen(c.count_at), vec2(30.0, 18.0));
        if let Some(Some(typed)) = self.number_field(ui, at, (id, 0), &count, msg!("Array count {}"), look) {
            self.array_typed(id, "count", &typed);
        }
        if let Some(rows_at) = c.rows_at {
            let at = Rect::from_center_size(screen(rows_at), vec2(30.0, 18.0));
            if let Some(Some(typed)) = self.number_field(ui, at, (id, 1), &c.rows.to_string(), msg!("Array rows {}"), look) {
                self.array_typed(id, "rows", &typed);
            }
        }
    }

    /// A count typed on the plan: `edit_array` with it, or what is wrong with it.
    fn array_typed(&mut self, id: Id, key: &str, typed: &str) {
        match typed.trim().parse::<usize>() {
            Ok(n) => {
                self.run("edit_array", json!({"id": id, key: n}));
            }
            Err(_) => self.status = Status { text: tf(msg!("`{}` is not a whole number"), &[typed]), error: true, folders: Vec::new() },
        }
    }

    /// A drag from the grip of the selected group's array: held while it goes, and on release the array's spacing (its
    /// angle, along a path) made what the drag says.
    pub(crate) fn array_grip_drag(&mut self, ui: &Ui, response: &egui::Response, rect: Rect, view: &bimcraft_core::render::View) {
        let m = &self.session.model;
        let array = match (self.selection.as_slice(), &self.tool) {
            (&[g], Tool::Modify) => core_array::of_group(m, g),
            _ => None,
        };
        let Some(id) = array else {
            self.array_grip = None;
            return;
        };
        let at = |q: P2| {
            let (x, y) = view.px(q);
            rect.min + vec2(x, y)
        };
        if response.drag_started_by(egui::PointerButton::Primary)
            && let Some(o) = ui.input(|i| i.pointer.press_origin())
            && core_array::controls(m, id).is_some_and(|c| at(c.grip).distance(o) <= GRIP)
        {
            self.array_grip = Some(id);
        }
        if self.array_grip.is_some_and(|held| held != id) {
            self.array_grip = None;
        }
        if self.array_grip.is_some() && response.drag_stopped() {
            self.array_grip = None;
            if let Some(q) = ui.input(|i| i.pointer.latest_pos())
                && let Some((_, p)) = core_array::dragged(m, id, view.mm((q.x - rect.min.x, q.y - rect.min.y)))
            {
                self.run("edit_array", p);
            }
        }
    }
}

/// How near, in points, a press takes an array's grip.
const GRIP: f32 = 8.0;
