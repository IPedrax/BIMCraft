//! Edit Railing: a railing type's rails, posts, balusters and panel. Across the top the type as it is being made, drawn
//! from its real pieces and kept between frames (`railingtype/drawn.rs`): on a level floor, up a stair with a landing, and
//! cut across at a larger scale, the whole height or, where the person asks for Detail, with its plain stretch left out. A
//! click on a part picks it. Under them the parts by kind on the left, added beside each kind's heading, and the picked
//! part's parameters on the right: the common ones in one column, the rest folded beside them, each fold saying what it is
//! set to. OK or Apply puts them on the type (`type`). Also Edit Hosts and Edit Path, for one railing selected.

mod drawn;

use std::collections::BTreeMap;
use std::sync::{Arc, Weak};

use bimcraft_core::family::Category;
use bimcraft_core::geom::P2;
use bimcraft_core::model::{
    AtPosts, Bracket, BracketTo, Element, Fitting, Grows, Id, MAX_COORD, Model, POST_PAST, PanelPart, ParameterKind, PartAt, PartShape,
    Placing, PostKind, PostPart, PostStand, RailEnd, RailPart, RailProfile, RailRole, RailingPartKind, RailingType, RunOn, Scope,
    Transition, WireMesh,
};
use bimcraft_core::railings::{self, Piece, Which};
use bimcraft_core::units::Units;
use bimcraft_i18n::msg;
use egui::{
    Color32, Context, DragValue, Grid, Id as UiId, Layout, Rect, RichText, Role, ScrollArea, Sense, Stroke, TextEdit, Ui, WidgetInfo, pos2,
    vec2,
};
use serde_json::{Value, json};

use crate::BimApp;
use crate::lang::{t, tf};
use crate::popup::Modal;
use crate::style::{canvas_pal, pal};
use crate::typeprops;

/// The window's width, and how tall its form is at most and at least: it is as tall as the main window has room for, so
/// its buttons are never off a small screen, and the drawings give up their height first.
const WIDTH: f32 = 1140.0;
const TALLEST: f32 = 740.0;
const LOWEST: f32 = 470.0;
/// How tall the parts and the parameters are under the drawings, and the least the drawings have.
const LOWER: f32 = 370.0;
const DRAWINGS: f32 = 130.0;
/// The parts' column and the common parameters' column; the folded ones have the rest.
const PARTS: f32 = 300.0;
const PARAMETERS: f32 = 370.0;
/// How tall a row of the parts' list is.
const ROW: f32 = 28.0;

/// Edit Railing: one railing type's parts as they are being made, which OK or Apply puts on the type.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RailingEditor {
    name: String,
    rails: Vec<RailPart>,
    posts: Vec<PostPart>,
    panel: Option<PanelPart>,
    /// How the line goes from a landing into a flight a riser above it.
    transition: Transition,
    /// The part picked; none, the whole railing's settings.
    selected: Option<Which>,
    /// The part whose row the pointer is over, lit in the drawings.
    hovered: Option<Which>,
    error: Option<String>,
    /// The drawings of the type as it is now, kept.
    kept: drawn::Kept,
    /// Where each part was last drawn on the level floor, on the screen: its first shape's middle.
    spots: Vec<(Which, egui::Pos2)>,
}

/// Whether `p` is the type's usual post, wherever no other kind stands.
fn usual(p: &PostPart) -> bool {
    p.kind == PostKind::Post && p.stands.is_empty()
}

/// The places a kind of post has to itself, ticked: never none, and not one another kind has (`taken`: its name).
fn stands_at(ui: &mut Ui, stands: &mut Vec<PostStand>, taken: &dyn Fn(PostStand) -> Option<String>) {
    for x in PostStand::ALL {
        let label = match x {
            PostStand::Start => msg!("Start (foot of the stairs)"),
            PostStand::End => msg!("End (head of the stairs)"),
            PostStand::Landings => msg!("Landings"),
            PostStand::Corners => msg!("Corners"),
        };
        row(ui, label, |ui| {
            let mut on = stands.contains(&x);
            let other = taken(x);
            let tip = match &other {
                Some(name) => tf("{} stands there.", &[name]),
                None => t("It stands in one place at least. Remove the part to have no such post.").to_string(),
            };
            let free = other.is_none() && !(on && stands.len() == 1);
            if ui.add_enabled(free, egui::Checkbox::without_text(&mut on)).on_disabled_hover_text(tip).changed() {
                stands.retain(|y| *y != x);
                if on {
                    stands.push(x);
                }
                stands.sort();
            }
        });
    }
}

/// The landings a railing crosses, kept while it is looked at: worked out again only when the model changed.
pub(crate) struct Landings {
    model: Weak<Model>,
    id: Id,
    /// Which host, which landing there, where, and how high.
    at: Vec<(usize, usize, P2, f64)>,
}

/// How wide a field for a number is, the same for each.
const FIELD: f32 = 108.0;

/// A length in a field of the project's units (`length.rs`), dragged or typed.
fn length(ui: &mut Ui, v: &mut f64) {
    number(ui, crate::length::model(v, -MAX_COORD..=MAX_COORD));
}

/// A number's field, as wide as the others.
fn number(ui: &mut Ui, field: DragValue) {
    ui.scope(|ui| {
        ui.spacing_mut().interact_size.x = FIELD;
        let r = ui.add(field);
        named(ui, r);
    });
}

/// A drop-down of `options`, by what each reads as.
fn pick<T: Clone + PartialEq>(ui: &mut Ui, salt: &str, value: &mut T, options: &[(T, String)]) {
    let now = options.iter().find(|(v, _)| v == value).map(|(_, l)| l.clone()).unwrap_or_default();
    let r = egui::ComboBox::from_id_salt(("railing-edit", salt)).selected_text(now).width(190.0).show_ui(ui, |ui| {
        for (v, l) in options {
            if ui.selectable_label(v == value, l).clicked() {
                *value = v.clone();
            }
        }
    });
    named(ui, r.response);
}

/// Which of a part's parameters are being laid out: all of them one under the other (a part's Properties), or, in Edit
/// Railing, the common ones in one column and then the folded ones in the next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pass {
    All,
    Common,
    Folded,
}

fn pass(ui: &Ui) -> Pass {
    ui.data(|d| d.get_temp(UiId::unique("railing-pass"))).unwrap_or(Pass::All)
}

fn set_pass(ui: &Ui, to: Pass) {
    ui.data_mut(|d| d.insert_temp(UiId::unique("railing-pass"), to));
}

/// Whether the section before this one showed its rows: its line of help shows with them.
fn shown(ui: &Ui, now: bool) {
    ui.data_mut(|d| d.insert_temp(UiId::unique("railing-shown"), now));
}

/// A section of the parameters: its name over a grid of rows.
fn section(ui: &mut Ui, title: &str, rows: impl FnOnce(&mut Ui)) {
    let here = pass(ui) != Pass::Folded;
    shown(ui, here);
    if !here {
        return;
    }
    ui.add_space(6.0);
    ui.label(RichText::new(t(title)).strong());
    ui.separator();
    rows_of(ui, title, rows);
}

/// A section less often needed. In Edit Railing it is folded to one row, its name and `says` (what it is set to), and a
/// click opens it; elsewhere it is a section as any.
fn folded(ui: &mut Ui, title: &str, says: &str, rows: impl FnOnce(&mut Ui)) {
    match pass(ui) {
        Pass::All => section(ui, title, rows),
        Pass::Common => shown(ui, false),
        Pass::Folded => {
            let id = UiId::unique(("railing-fold", title));
            let mut open = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
            let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
            let name = t(title).to_string();
            r.widget_info(|| WidgetInfo::labeled(Role::Button, true, &name));
            if r.clicked() {
                open = !open;
                ui.data_mut(|d| d.insert_temp(id, open));
            }
            let p = ui.painter_at(rect);
            if r.hovered() {
                p.rect_filled(rect, 4.0, pal().hover_fill);
            }
            let middle = rect.center().y;
            let font = egui::FontId::proportional(13.0);
            arrow(&p, pos2(rect.left() + 10.0, middle), open, pal().muted);
            let named = p.text(pos2(rect.left() + 22.0, middle), egui::Align2::LEFT_CENTER, &name, font.clone(), pal().text);
            // What it is set to, in what room its name leaves.
            let room = rect.right() - 6.0 - named.right() - 12.0;
            let said = p.layout_no_wrap(t(says).to_string(), egui::FontId::proportional(12.0), pal().muted);
            if !says.is_empty() && said.size().x <= room {
                p.galley(pos2(rect.right() - 6.0 - said.size().x, middle - said.size().y / 2.0), said, pal().muted);
            }
            p.line_segment([rect.left_bottom(), rect.right_bottom()], Stroke::new(1.0, pal().border));
            shown(ui, open);
            if open {
                ui.add_space(4.0);
                rows_of(ui, title, rows);
                ui.add_space(4.0);
            }
        }
    }
}

/// A small arrow at `c`: down for what is open or drops down, to the right for what is folded.
fn arrow(p: &egui::Painter, c: egui::Pos2, down: bool, colour: Color32) {
    let points = if down {
        vec![c + vec2(-4.0, -2.5), c + vec2(4.0, -2.5), c + vec2(0.0, 3.0)]
    } else {
        vec![c + vec2(-2.5, -4.0), c + vec2(3.0, 0.0), c + vec2(-2.5, 4.0)]
    };
    p.add(egui::Shape::convex_polygon(points, colour, Stroke::NONE));
}

/// Rows that need no name over them, with the common parameters; `id` tells them from the other sections'.
fn grid(ui: &mut Ui, id: &str, rows: impl FnOnce(&mut Ui)) {
    let here = pass(ui) != Pass::Folded;
    shown(ui, here);
    if here {
        ui.add_space(6.0);
        rows_of(ui, id, rows);
    }
}

fn rows_of(ui: &mut Ui, id: &str, rows: impl FnOnce(&mut Ui)) {
    Grid::new(("railing-section", id)).num_columns(2).min_col_width(150.0).spacing(vec2(10.0, 6.0)).show(ui, rows);
}

/// A row of a section: its label, and what it holds.
fn row(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui)) {
    let l = ui.label(t(label));
    ui.data_mut(|d| d.insert_temp(UiId::unique("railing-row"), l.id));
    add(ui);
    ui.end_row();
}

/// A field named by its row's label, for a screen reader.
fn named(ui: &Ui, field: egui::Response) -> egui::Response {
    match ui.data(|d| d.get_temp::<UiId>(UiId::unique("railing-row"))) {
        Some(label) => field.labelled_by(label),
        None => field,
    }
}

/// A line of help under a section, in small grey letters.
fn hint(ui: &mut Ui, text: &str) {
    if !ui.data(|d| d.get_temp::<bool>(UiId::unique("railing-shown"))).unwrap_or(true) {
        return;
    }
    ui.add(egui::Label::new(RichText::new(t(text)).small().color(pal().muted)).wrap());
}

/// How a railing's balusters are spaced: one choice, for what the type holds as `per_tread` and `single`, which never go
/// together.
#[derive(Clone, Copy, Debug, PartialEq)]
enum SpaceBy {
    Distance,
    PerTread,
    One,
}

/// What balusters are given when they are first spaced per tread, or by a distance they have none of, mm.
const PER_TREAD: u32 = 2;
const SPACING: f64 = 120.0;

impl SpaceBy {
    fn of(p: &PostPart) -> SpaceBy {
        match p {
            _ if p.single => SpaceBy::One,
            _ if p.per_tread > 0 => SpaceBy::PerTread,
            _ => SpaceBy::Distance,
        }
    }

    fn set(self, p: &mut PostPart) {
        p.single = self == SpaceBy::One;
        p.per_tread = if self == SpaceBy::PerTread { p.per_tread.max(PER_TREAD) } else { 0 };
        if self != SpaceBy::One && p.spacing <= 0.0 {
            p.spacing = SPACING;
        }
    }

    fn all() -> [(SpaceBy, String); 3] {
        [
            (SpaceBy::Distance, t(msg!("Distance")).to_string()),
            (SpaceBy::PerTread, t(msg!("Number per tread")).to_string()),
            (SpaceBy::One, t(msg!("One in each bay")).to_string()),
        ]
    }

    fn about(self) -> &'static str {
        match self {
            SpaceBy::Distance => msg!(
                "Balusters fill each bay, from one post to the next. Spread evenly keeps them no more than this far apart. The other choices keep them exactly this far apart from the start, the centre or the end of the bay, moved by the pattern offset."
            ),
            SpaceBy::PerTread => msg!(
                "Every tread has this many balusters, evenly along the flight. On landings and level runs they are spread evenly, no more than the space between apart."
            ),
            SpaceBy::One => msg!("Places a single baluster in each bay. Add several, each with its own place, to build a pattern."),
        }
    }
}

/// Colour `a` part of the way (`k` of it) to `b`.
fn mix(a: Color32, b: Color32, k: f32) -> Color32 {
    let at = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * k).round() as u8;
    Color32::from_rgb(at(a.r(), b.r()), at(a.g(), b.g()), at(a.b(), b.b()))
}

impl RailingEditor {
    pub(crate) fn new(m: &Model, name: &str) -> Option<RailingEditor> {
        let t = m.types.railing.get(name)?;
        let (rails, posts, panel) = railings::stack(t);
        let selected = (!rails.is_empty()).then_some(Which::Rail(0));
        let mut d = RailingEditor {
            name: name.to_string(),
            rails,
            posts,
            panel,
            transition: t.transition,
            selected,
            hovered: None,
            error: None,
            kept: drawn::Kept::default(),
            spots: Vec::new(),
        };
        d.newels_as_posts();
        Some(d)
    }

    /// A newel the usual post names for the start or the end, as a post of its own that stands there: the same railing, said
    /// the one way this window says it.
    fn newels_as_posts(&mut self) {
        let picked = self.selected;
        for at in [PostStand::Start, PostStand::End] {
            let has = self.posts.iter().find(|p| usual(p)).is_some_and(|q| match at {
                PostStand::Start => q.start_family.is_some(),
                _ => q.end_family.is_some(),
            });
            let ends = self.posts.iter().find(|p| usual(p)).is_some_and(|q| !q.skip_ends);
            if has && ends && self.posts.iter().all(|p| !p.stands.contains(&at)) {
                let Some(q) = self.posts.iter().find(|p| usual(p)).cloned() else { return };
                let (name, own) = match at {
                    PostStand::Start => (msg!("Start Newel"), q.start_family.clone()),
                    _ => (msg!("End Newel"), q.end_family.clone()),
                };
                let name = Self::fresh(name, self.posts.iter().map(|p| p.name.clone()));
                self.posts.push(Self::newel(&q, at, name, own));
            }
        }
        let placed: Vec<PostStand> = self.posts.iter().flat_map(|p| p.stands.iter().copied()).collect();
        if let Some(q) = self.posts.iter_mut().find(|p| usual(p)) {
            if placed.contains(&PostStand::Start) {
                q.start_family = None;
            }
            if placed.contains(&PostStand::End) {
                q.end_family = None;
            }
        }
        self.selected = picked;
    }

    /// How many times the drawings were made, and where a part is drawn on the level floor: what the tests ask.
    #[cfg(test)]
    pub(crate) fn drawings_made(&self) -> usize {
        self.kept.made
    }

    #[cfg(test)]
    pub(crate) fn spot(&self, w: Which) -> Option<egui::Pos2> {
        self.spots.iter().find(|(x, _)| *x == w).map(|(_, at)| *at)
    }

    #[cfg(test)]
    pub(crate) fn picked(&self) -> Option<Which> {
        self.selected
    }

    #[cfg(test)]
    pub(crate) fn post_names(&self) -> Vec<(String, Vec<PostStand>)> {
        self.posts.iter().map(|p| (p.name.clone(), p.stands.clone())).collect()
    }

    /// The usual post `q` standing at `at` alone, as a post of its own with this name and family.
    fn newel(q: &PostPart, at: PostStand, name: String, family: Option<RailProfile>) -> PostPart {
        PostPart {
            name,
            stands: vec![at],
            family,
            start_family: None,
            end_family: None,
            spacing: 0.0,
            steps: 0,
            skip_ends: false,
            skip_landings: false,
            flight_ends: false,
            ..q.clone()
        }
    }

    /// The posts as the type keeps them: a post standing at the start or the end alone that is the usual post but for
    /// its name and family goes back into the usual post's own start or end family, as it was before the window showed
    /// it as a post. So a type opened and saved is the same type, and what was changed by hand on a railing's first
    /// post, which goes by the post's name, stays on it.
    fn saved_posts(&self) -> Vec<PostPart> {
        let mut posts = self.posts.clone();
        for at in [PostStand::Start, PostStand::End] {
            let Some(q) = posts.iter().find(|p| usual(p)).cloned() else { break };
            let free = match at {
                PostStand::Start => q.start_family.is_none(),
                _ => q.end_family.is_none(),
            };
            if !free || q.skip_ends {
                continue;
            }
            let found = posts
                .iter()
                .position(|p| p.stands == [at] && p.family.is_some() && *p == Self::newel(&q, at, p.name.clone(), p.family.clone()));
            if let Some(i) = found {
                let p = posts.remove(i);
                if let Some(q) = posts.iter_mut().find(|p| usual(p)) {
                    match at {
                        PostStand::Start => q.start_family = p.family,
                        _ => q.end_family = p.family,
                    }
                }
            }
        }
        posts
    }

    /// The type as it is being made.
    fn draft(&self) -> RailingType {
        let mut t =
            RailingType { rails: self.rails.clone(), posts: self.posts.clone(), panel: self.panel.clone(), ..RailingType::default() };
        t.height = railings::height(&t).max(1.0);
        t
    }

    /// A name for a new part that none of `taken` has: `base`, then `base 2`, `base 3`…
    fn fresh(base: &str, taken: impl Iterator<Item = String> + Clone) -> String {
        (1..)
            .map(|i| if i == 1 { base.to_string() } else { format!("{base} {i}") })
            .find(|n| !taken.clone().any(|x| &x == n))
            .unwrap_or_default()
    }

    fn add_rail(&mut self) {
        let name = Self::fresh("Rail", self.rails.iter().map(|r| r.name.clone()));
        let below = self.rails.iter().map(|r| r.height).fold(f64::MAX, f64::min);
        let height = if below == f64::MAX { 1000.0 } else { (below / 2.0).max(100.0) };
        self.rails.push(RailPart { name, width: 40.0, depth: 40.0, height, ..RailPart::default() });
        self.selected = Some(Which::Rail(self.rails.len() - 1));
    }

    fn add_post(&mut self, kind: PostKind) {
        let base = if kind == PostKind::Post { "Post" } else { "Baluster" };
        let name = Self::fresh(base, self.posts.iter().map(|p| p.name.clone()));
        let top = self.rails.iter().max_by(|a, b| a.height.total_cmp(&b.height)).map(|r| r.name.clone());
        let p = match kind {
            PostKind::Post => PostPart { name, kind, width: 60.0, depth: 60.0, spacing: 1200.0, top, ..PostPart::default() },
            PostKind::Baluster => PostPart { name, kind, width: 20.0, depth: 20.0, spacing: 120.0, top, ..PostPart::default() },
        };
        if kind == PostKind::Post && self.posts.iter().any(usual) {
            self.add_kind();
            return;
        }
        self.posts.push(p);
        self.selected = Some(Which::Post(self.posts.len() - 1));
    }

    /// One more kind of post: the usual one again, at the first place no kind has to itself yet, to be made other than it.
    fn add_kind(&mut self) {
        let (Some(at), Some(q)) = (railings::posts::free(&self.posts).first().copied(), self.posts.iter_mut().find(|p| usual(p))) else {
            return;
        };
        // A newel the usual post has there is this one's now.
        let own = match at {
            PostStand::Start => q.start_family.take(),
            PostStand::End => q.end_family.take(),
            PostStand::Landings | PostStand::Corners => None,
        };
        let mut p = PostPart {
            stands: vec![at],
            family: own.or(q.family.clone()),
            start_family: None,
            end_family: None,
            spacing: 0.0,
            steps: 0,
            skip_ends: false,
            skip_landings: false,
            flight_ends: false,
            ..q.clone()
        };
        // Named as any post is, not after its place: that is ticked, and may be ticked otherwise.
        p.name = Self::fresh(&p.name, self.posts.iter().map(|p| p.name.clone()));
        self.posts.push(p);
        self.selected = Some(Which::Post(self.posts.len() - 1));
    }

    fn add_panel(&mut self) {
        let top = self.rails.iter().max_by(|a, b| a.height.total_cmp(&b.height)).map(|r| r.name.clone());
        self.panel = Some(PanelPart { thickness: 12.0, bottom: 100.0, top, top_gap: 20.0, side_gap: 20.0, ..PanelPart::default() });
        self.selected = Some(Which::Panel);
    }

    /// A copy of the part picked, picked.
    fn duplicate(&mut self) {
        match self.selected {
            Some(Which::Rail(i)) => {
                let Some(mut r) = self.rails.get(i).cloned() else { return };
                r.name = Self::fresh(&r.name, self.rails.iter().map(|r| r.name.clone()));
                self.rails.push(r);
                self.selected = Some(Which::Rail(self.rails.len() - 1));
            }
            Some(Which::Post(i)) if self.posts.get(i).is_some_and(|p| p.kind == PostKind::Post) => self.add_kind(),
            Some(Which::Post(i)) => {
                let Some(mut p) = self.posts.get(i).cloned() else { return };
                p.name = Self::fresh(&p.name, self.posts.iter().map(|p| p.name.clone()));
                self.posts.push(p);
                self.selected = Some(Which::Post(self.posts.len() - 1));
            }
            _ => {}
        }
    }

    fn remove(&mut self, which: Which) {
        match which {
            Which::Rail(i) if i < self.rails.len() => {
                let gone = self.rails.remove(i).name;
                // What stood on it or went up to it goes to the host and the top instead.
                for p in &mut self.posts {
                    for end in [&mut p.bottom, &mut p.top] {
                        if end.as_deref() == Some(gone.as_str()) {
                            *end = None;
                        }
                    }
                }
                if let Some(pn) = &mut self.panel
                    && pn.top.as_deref() == Some(gone.as_str())
                {
                    pn.top = None;
                }
            }
            Which::Post(i) if i < self.posts.len() => {
                self.posts.remove(i);
            }
            Which::Panel => self.panel = None,
            _ => {}
        }
        self.selected = None;
    }

    /// The colour a part shows in: its material's, or the railing's grey; the one picked in the accent.
    fn colour(&self, m: &Model, w: Which) -> Color32 {
        if self.selected == Some(w) {
            return canvas_pal().accent;
        }
        let material = match w {
            Which::Rail(i) => self.rails.get(i).map(|r| r.material.as_str()),
            Which::Post(i) => self.posts.get(i).map(|p| p.material.as_str()),
            Which::Panel => self.panel.as_ref().map(|p| p.material.as_str()),
        };
        let base = material
            .and_then(|n| m.materials.get(n))
            .map_or(Color32::from_rgb(120, 122, 128), |x| Color32::from_rgb(x.color[0], x.color[1], x.color[2]));
        if w == Which::Panel { base.gamma_multiply(0.55) } else { base }
    }

    /// What a row of the parts' list says of its part, beside its name.
    fn says(&self, m: &Model, w: Which) -> String {
        let shaped = |shape: PartShape, of: Option<&RailProfile>, width: f64, depth: f64| match (of, shape) {
            (Some(f), _) => f.type_name.clone(),
            (None, PartShape::Circle) => tf("{} round", &[&m.length(width)]),
            (None, PartShape::Rectangle) => format!("{} × {}", m.length(width), m.length(depth)),
        };
        match w {
            Which::Rail(i) => self.rails.get(i).map_or_else(String::new, |r| {
                tf("{} · at {}", &[&shaped(r.shape, r.profile.as_ref(), r.width, r.depth), &m.length(r.height)])
            }),
            Which::Post(i) => self.posts.get(i).map_or_else(String::new, |q| {
                let shape = shaped(q.shape, q.family.as_ref(), q.width, q.depth);
                match SpaceBy::of(q) {
                    _ if !q.stands.is_empty() => shape,
                    SpaceBy::PerTread => tf("{} · {} per tread", &[&shape, &q.per_tread.to_string()]),
                    SpaceBy::One => shape,
                    SpaceBy::Distance => tf("{} · {} apart", &[&shape, &m.length(q.spacing)]),
                }
            }),
            Which::Panel => self
                .panel
                .as_ref()
                .map_or_else(String::new, |pn| tf("{} · {} above the floor", &[&m.length(pn.thickness), &m.length(pn.bottom)])),
        }
    }

    /// One row of the parts' list: the part's name and what it is, picked by a click; at its end Duplicate, on the row
    /// picked, and the button that removes it. None is the whole railing's row.
    fn part_row(&mut self, ui: &mut Ui, w: Option<Which>, name: &str, says: &str, gone: &mut Option<Which>, copy: &mut bool) {
        let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
        let picked = self.selected == w;
        let label = if name.is_empty() { t("(no name)").to_string() } else { name.to_string() };
        r.widget_info(|| WidgetInfo::selected(Role::Button, true, picked, &label));
        if r.clicked() {
            self.selected = w;
        }
        if r.hovered() && w.is_some() {
            self.hovered = w;
        }
        let p = ui.painter_at(rect);
        if picked {
            p.rect_filled(rect, 4.0, pal().select_fill);
            p.rect_filled(Rect::from_min_size(rect.min, vec2(3.0, rect.height())), 1.0, pal().accent);
        } else if r.hovered() {
            p.rect_filled(rect, 4.0, pal().hover_fill);
        }
        // The buttons first, so the words know what room they leave.
        let copies = picked && matches!(w, Some(Which::Rail(_) | Which::Post(_)));
        let buttons = if w.is_none() {
            0.0
        } else if copies {
            56.0
        } else {
            30.0
        };
        if let Some(w) = w {
            let at = Rect::from_min_max(pos2(rect.right() - buttons, rect.top()), rect.max);
            ui.scope_builder(egui::UiBuilder::new().max_rect(at).layout(Layout::right_to_left(egui::Align::Center)), |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                if crate::icon_button(ui, crate::icons::Icon::Close, &tf("Remove {}", &[&label])).clicked() {
                    *gone = Some(w);
                }
                if copies && crate::icon_button(ui, crate::icons::Icon::Copy, msg!("Duplicate")).clicked() {
                    *copy = true;
                }
            });
        }
        let middle = rect.center().y;
        let named =
            p.text(pos2(rect.left() + 12.0, middle), egui::Align2::LEFT_CENTER, &label, egui::FontId::proportional(13.0), pal().text);
        let room = rect.right() - buttons - 6.0 - named.right() - 10.0;
        if room > 40.0 && !says.is_empty() {
            let mut job = egui::text::LayoutJob::simple_singleline(says.to_string(), egui::FontId::proportional(12.0), pal().muted);
            job.wrap = egui::text::TextWrapping::truncate_at_width(room);
            let said = p.layout_job(job);
            p.galley(pos2(named.right() + 10.0, middle - said.size().y / 2.0), said, pal().muted);
        }
    }

    /// The parts by kind, the whole railing first: each kind's heading with its Add at the end, and a row for each part.
    fn parts(&mut self, ui: &mut Ui, m: &Model) {
        self.hovered = None;
        let (mut gone, mut copy) = (None, false);
        ScrollArea::vertical().id_salt("railing-parts").auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            let high = tf("{} high", &[&m.length(railings::built_height(m, &self.draft()))]);
            self.part_row(ui, None, t("Whole Railing"), &high, &mut gone, &mut copy);
            let rails: Vec<(Which, String)> = self.rails.iter().enumerate().map(|(i, r)| (Which::Rail(i), r.name.clone())).collect();
            let of = |kind: PostKind| -> Vec<(Which, String)> {
                self.posts.iter().enumerate().filter(|(_, p)| p.kind == kind).map(|(i, p)| (Which::Post(i), p.name.clone())).collect()
            };
            let panel: Vec<(Which, String)> = self.panel.iter().map(|_| (Which::Panel, t("Panel").to_string())).collect();
            let one = self.posts.iter().any(usual);
            let full = one && railings::posts::free(&self.posts).is_empty();
            let post_tip = match (full, one) {
                (true, _) => msg!("The start, the end, the landings and the corners each have a post of their own already."),
                (false, true) => msg!("Add another post, and tick where it stands"),
                (false, false) => msg!("Add posts"),
            };
            let has_panel = self.panel.is_some();
            let kinds = [
                (msg!("Rails"), rails, msg!("+ Add Rail"), true, msg!("Add a rail"), 0),
                (msg!("Posts"), of(PostKind::Post), msg!("+ Add Post"), !full, post_tip, 1),
                (msg!("Balusters"), of(PostKind::Baluster), msg!("+ Add Baluster"), true, msg!("Add balusters"), 2),
                (
                    msg!("Panel"),
                    panel,
                    msg!("+ Add Panel"),
                    !has_panel,
                    if has_panel {
                        msg!("A railing has one panel between each pair of posts.")
                    } else {
                        msg!("Add a panel between the posts")
                    },
                    3,
                ),
            ];
            for (title, items, add, can, tip, what) in kinds {
                ui.add_space(4.0);
                let (band, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
                ui.painter().rect_filled(band, 4.0, pal().bar);
                ui.scope_builder(
                    egui::UiBuilder::new().max_rect(band.shrink2(vec2(10.0, 0.0))).layout(Layout::left_to_right(egui::Align::Center)),
                    |ui| {
                        ui.label(RichText::new(t(title)).small().strong().color(pal().muted));
                        ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                            let link = egui::Button::new(RichText::new(t(add)).color(pal().accent_ink)).frame(false);
                            if ui.add_enabled(can, link).on_hover_text(t(tip)).on_disabled_hover_text(t(tip)).clicked() {
                                match what {
                                    0 => self.add_rail(),
                                    1 => self.add_post(PostKind::Post),
                                    2 => self.add_post(PostKind::Baluster),
                                    _ => self.add_panel(),
                                }
                            }
                        });
                    },
                );
                if items.is_empty() {
                    ui.horizontal(|ui| {
                        ui.add_space(12.0);
                        ui.label(RichText::new(t("None")).color(pal().muted));
                    });
                }
                for (w, name) in items {
                    let says = self.says(m, w);
                    self.part_row(ui, Some(w), &name, &says, &mut gone, &mut copy);
                }
            }
        });
        if copy {
            self.duplicate();
        }
        if let Some(w) = gone {
            self.remove(w);
        }
    }

    /// The middle column: the picked part's parameters, by section.
    fn parameters(&mut self, ui: &mut Ui, m: &Model) {
        let none = t("None").to_string();
        let materials: Vec<(String, String)> =
            std::iter::once((String::new(), none.clone())).chain(m.materials.keys().map(|k| (k.clone(), k.clone()))).collect();
        let shapes = [(PartShape::Rectangle, t("Rectangle").to_string()), (PartShape::Circle, t("Circle").to_string())];
        // What shapes a rail, in one list: a rectangle, a circle, then each type of each profile family the project has.
        let rail_shapes: Vec<((PartShape, Option<RailProfile>), String)> = shapes
            .iter()
            .map(|(s, label)| ((*s, None), label.clone()))
            .chain(m.families.iter().filter(|(_, f)| f.is_profile()).flat_map(|(name, f)| {
                f.types.keys().map(move |ty| {
                    let of = RailProfile { family: name.clone(), type_name: ty.clone() };
                    ((PartShape::Rectangle, Some(of)), format!("{name} : {ty}"))
                })
            }))
            .collect();
        // What shapes a post or a baluster, in one list: a rectangle, a circle, then each type of each baluster family.
        let uprights: Vec<((PartShape, Option<RailProfile>), String)> = shapes
            .iter()
            .map(|(s, label)| ((*s, None), label.clone()))
            .chain(m.families.iter().filter(|(_, f)| f.category == Category::Baluster).flat_map(|(name, f)| {
                f.types.keys().map(move |ty| {
                    let of = RailProfile { family: name.clone(), type_name: ty.clone() };
                    ((PartShape::Rectangle, Some(of)), format!("{name} : {ty}"))
                })
            }))
            .collect();
        let names: Vec<String> = self.rails.iter().map(|r| r.name.clone()).collect();
        let refs = |first: &str| -> Vec<(Option<String>, String)> {
            std::iter::once((None, t(first).to_string())).chain(names.iter().map(|n| (Some(n.clone()), n.clone()))).collect()
        };
        let mut renamed: Option<(String, String)> = None;
        match self.selected {
            Some(Which::Rail(i)) => {
                let has_posts = self.posts.iter().any(|p| p.kind == PostKind::Post);
                let Some(r) = self.rails.get_mut(i) else { return };
                let was = r.name.clone();
                section(ui, msg!("General"), |ui| {
                    row(ui, msg!("Name"), |ui| {
                        let field = ui.add(TextEdit::singleline(&mut r.name).desired_width(190.0));
                        if named(ui, field).lost_focus() && r.name != was {
                            renamed = Some((was.clone(), r.name.clone()));
                        }
                    });
                });
                hint(ui, msg!("Posts and balusters can go up to a rail by its name."));
                section(ui, msg!("Shape"), |ui| {
                    let mut now = (if r.profile.is_some() { PartShape::Rectangle } else { r.shape }, r.profile.clone());
                    row(ui, msg!("Shape"), |ui| pick(ui, "rail-shape", &mut now, &rail_shapes));
                    // A profile leaves the rail's own shape as it was, for when it goes.
                    if now.1.is_none() && (r.profile.is_some() || now.0 != r.shape) {
                        r.shape = now.0;
                    }
                    r.profile = now.1;
                    if r.profile.is_none() {
                        let round = r.shape == PartShape::Circle;
                        row(ui, if round { msg!("Diameter") } else { msg!("Width") }, |ui| length(ui, &mut r.width));
                        if !round {
                            row(ui, msg!("Height of the bar"), |ui| length(ui, &mut r.depth));
                        }
                    }
                });
                if r.profile.is_some() {
                    hint(
                        ui,
                        msg!(
                            "A profile shapes the rail: its origin at the rail's height on the rail's line, drawn as if looking along the railing."
                        ),
                    );
                }
                section(ui, msg!("Position"), |ui| {
                    let height = if r.profile.is_some() { msg!("Height of its origin") } else { msg!("Height of its top") };
                    row(ui, height, |ui| length(ui, &mut r.height));
                    row(ui, msg!("Side offset"), |ui| length(ui, &mut r.offset));
                });
                hint(
                    ui,
                    msg!(
                        "The height is measured from the stair nosing or the floor. A side offset moves it to the left (plus) or right (minus) of the railing line."
                    ),
                );
                ui.add_space(6.0);
                grid(ui, "Material", |ui| {
                    row(ui, msg!("Material"), |ui| pick(ui, "rail-material", &mut r.material, &materials));
                });
                let says = match r.at_posts {
                    AtPosts::Over => msg!("Runs over"),
                    AtPosts::Stops => msg!("Stops at"),
                    AtPosts::Beside => msg!("Passes beside"),
                };
                folded(ui, msg!("Posts"), says, |ui| {
                    let ways = [
                        (AtPosts::Over, t("Runs over").to_string()),
                        (AtPosts::Stops, t("Stops at").to_string()),
                        (AtPosts::Beside, t("Passes beside").to_string()),
                    ];
                    row(ui, msg!("At posts"), |ui| pick(ui, "rail-at-posts", &mut r.at_posts, &ways));
                    let over = r.at_posts == AtPosts::Over;
                    if !over {
                        r.cap = 0.0;
                    }
                    row(ui, msg!("Cap diameter"), |ui| {
                        ui.add_enabled_ui(over, |ui| length(ui, &mut r.cap));
                    });
                });
                hint(ui, msg!("A cap is the rail widened to a circle over each post it runs over, where it is level. 0 makes none."));
                let says = match (r.role, r.bracket.as_ref().map(|b| b.to)) {
                    (_, Some(BracketTo::Post)) => msg!("Brackets off the posts"),
                    (_, Some(BracketTo::Wall)) => msg!("Brackets off a wall"),
                    (RailRole::None, None) => msg!("Neither"),
                    (RailRole::Guard, None) => msg!("Guard"),
                    (RailRole::Handrail, None) => msg!("Handrail"),
                    (RailRole::Both, None) => msg!("Guard and handrail"),
                };
                folded(ui, msg!("Purpose"), says, |ui| {
                    let roles = [
                        (RailRole::None, t("Neither").to_string()),
                        (RailRole::Guard, t("Guard").to_string()),
                        (RailRole::Handrail, t("Handrail").to_string()),
                        (RailRole::Both, t("Guard and handrail").to_string()),
                    ];
                    row(ui, msg!("Used as"), |ui| pick(ui, "rail-role", &mut r.role, &roles));
                    let mut carried = r.bracket.as_ref().map(|b| b.to);
                    let ways = [
                        (None, t("No brackets").to_string()),
                        (Some(BracketTo::Post), t("Brackets off the posts").to_string()),
                        (Some(BracketTo::Wall), t("Brackets off a wall").to_string()),
                    ];
                    row(ui, msg!("Carried by"), |ui| {
                        ui.add_enabled_ui(r.at_posts != AtPosts::Stops, |ui| pick(ui, "rail-bracket", &mut carried, &ways));
                    });
                    if r.at_posts == AtPosts::Stops {
                        carried = None;
                    }
                    if carried != r.bracket.as_ref().map(|b| b.to) {
                        // Off a wall, 1-1/2 in clear of it and a bracket every 4 ft to start with.
                        r.bracket = carried.map(|to| match to {
                            BracketTo::Wall => Bracket { to, spacing: 1219.2, reach: 38.1 + r.width.max(20.0) / 2.0, ..Bracket::default() },
                            BracketTo::Post => Bracket { to, spacing: if has_posts { 0.0 } else { 1219.2 }, ..Bracket::default() },
                        });
                    }
                    if let Some(b) = &mut r.bracket {
                        row(ui, msg!("Bracket spacing"), |ui| length(ui, &mut b.spacing));
                        row(ui, msg!("Bracket diameter"), |ui| length(ui, &mut b.width));
                        row(ui, msg!("Bracket drop below the rail"), |ui| length(ui, &mut b.drop));
                        if b.to == BracketTo::Wall {
                            row(ui, msg!("Wall to rail center"), |ui| length(ui, &mut b.reach));
                        }
                        row(ui, msg!("Bracket material"), |ui| pick(ui, "bracket-material", &mut b.material, &materials));
                    }
                });
                hint(
                    ui,
                    msg!(
                        "Spacing 0 puts a bracket at each post. The wall is to the left of the railing, or to its right when it is flipped."
                    ),
                );
                let says = match r.run_on.as_ref().map(|x| x.ends) {
                    None => msg!("Stops with the stair"),
                    Some(RailEnd::Open) => msg!("Runs on"),
                    Some(RailEnd::Wall) => msg!("Runs on, then into the wall"),
                    Some(RailEnd::Guard) => msg!("Runs on, then back to the guard"),
                    Some(RailEnd::Floor) => msg!("Runs on, then down to the floor"),
                };
                folded(ui, msg!("Past the Stair"), says, |ui| {
                    // Where it can end: in its wall, or in the guard it stands beside, only where it has one.
                    let walled = r.bracket.as_ref().is_some_and(|b| b.to == BracketTo::Wall);
                    let beside = r.offset.abs() > r.width;
                    let mut ends = r.run_on.as_ref().map(|x| x.ends);
                    let mut ways = vec![(None, t("Stops with the stair").to_string()), (Some(RailEnd::Open), t("Runs on").to_string())];
                    if walled {
                        ways.push((Some(RailEnd::Wall), t("Runs on, then into the wall").to_string()));
                    }
                    if beside {
                        ways.push((Some(RailEnd::Guard), t("Runs on, then back to the guard").to_string()));
                    }
                    ways.push((Some(RailEnd::Floor), t("Runs on, then down to the floor").to_string()));
                    row(ui, msg!("At the stair's ends"), |ui| pick(ui, "rail-run-on", &mut ends, &ways));
                    // What it ended in, its wall or its guard, taken from it: it runs on only.
                    if ends.is_some_and(|e| (e == RailEnd::Wall && !walled) || (e == RailEnd::Guard && !beside)) {
                        ends = Some(RailEnd::Open);
                    }
                    r.run_on = match (ends, r.run_on.take()) {
                        (None, _) => None,
                        (Some(ends), None) => Some(railings::run_on_code(m, ends)),
                        (Some(ends), Some(x)) => Some(RunOn { ends, ..x }),
                    };
                    if let Some(x) = &mut r.run_on {
                        row(ui, msg!("Past the top step"), |ui| length(ui, &mut x.top));
                        row(ui, msg!("Past the bottom step, in treads"), |ui| {
                            number(ui, DragValue::new(&mut x.bottom).range(0.0..=10.0).speed(0.1).max_decimals(2));
                        });
                        row(ui, "", |ui| {
                            let code = railings::run_on_code(m, x.ends);
                            let tip = tf(
                                "{}: {} past the top step, {} treads past the bottom one",
                                &[t(&m.building_code().name), &m.with_unit(code.top), &((code.bottom * 100.0).round() / 100.0).to_string()],
                            );
                            if ui.button(t("Set to Building Code")).on_hover_text(tip).clicked() {
                                *x = code;
                            }
                        });
                    }
                });
                let says = match r.fitting {
                    Fitting::Usual => msg!("As the connection says"),
                    Fitting::Eased => msg!("Curved fitting"),
                    Fitting::Mitred => msg!("Mitered"),
                };
                folded(ui, msg!("Connections"), says, |ui| {
                    let bends = [
                        (Fitting::Usual, t("As the connection says").to_string()),
                        (Fitting::Eased, t("Curved fitting").to_string()),
                        (Fitting::Mitred, t("Mitered").to_string()),
                    ];
                    row(ui, msg!("Where the slope changes"), |ui| pick(ui, "rail-fitting", &mut r.fitting, &bends));
                    row(ui, msg!("Round where the slope changes"), |ui| length(ui, &mut r.bend));
                    row(ui, msg!("Round at corners"), |ui| length(ui, &mut r.corner));
                });
                hint(ui, msg!("The radius of the curve. 0 makes a sharp corner."));
                let says = if r.extend_start == 0.0 && r.extend_end == 0.0 { msg!("Not extended") } else { msg!("Extended") };
                folded(ui, msg!("Ends"), says, |ui| {
                    row(ui, msg!("Extend at the start"), |ui| length(ui, &mut r.extend_start));
                    row(ui, msg!("Extend at the end"), |ui| length(ui, &mut r.extend_end));
                });
                hint(ui, msg!("The rail goes on past the end of the railing by this much, level. Each railing can add more."));
                part_params(ui, m, "railingrail", Scope::Type, &mut r.params);
            }
            Some(Which::Post(i)) => {
                let another_post = self.posts.iter().enumerate().any(|(k, p)| k != i && p.kind == PostKind::Post);
                let others: Vec<(PostStand, String)> = self
                    .posts
                    .iter()
                    .enumerate()
                    .filter(|(k, _)| *k != i)
                    .flat_map(|(_, p)| p.stands.iter().map(|x| (*x, p.name.clone())))
                    .collect();
                let taken = |x: PostStand| others.iter().find(|(y, _)| *y == x).map(|(_, name)| name.clone());
                let Some(q) = self.posts.get_mut(i) else { return };
                let post = q.kind == PostKind::Post;
                section(ui, msg!("General"), |ui| {
                    row(ui, msg!("Name"), |ui| {
                        let field = ui.add(TextEdit::singleline(&mut q.name).desired_width(190.0));
                        named(ui, field);
                    });
                    let kinds = [(PostKind::Post, t("Post").to_string()), (PostKind::Baluster, t("Baluster").to_string())];
                    if post || !another_post {
                        row(ui, msg!("Kind"), |ui| pick(ui, "post-kind", &mut q.kind, &kinds));
                    }
                    // A post is no row of balusters: neither way of spacing one is a post's.
                    if q.kind == PostKind::Post {
                        (q.per_tread, q.single) = (0, false);
                    } else {
                        if !q.stands.is_empty() && q.spacing == 0.0 {
                            q.spacing = 120.0;
                        }
                        q.stands.clear();
                    }
                });
                hint(ui, msg!("A post always stands on the floor or the stair. A baluster can also stand on a rail."));
                // Whether it has places of its own, not every place no other kind has.
                let placed = !q.stands.is_empty();
                if placed {
                    section(ui, msg!("Stands at"), |ui| stands_at(ui, &mut q.stands, &taken));
                    hint(ui, msg!("This post stands only where it is ticked. The other posts stand everywhere else."));
                }
                section(ui, msg!("Shape"), |ui| {
                    let mut now = (if q.family.is_some() { PartShape::Rectangle } else { q.shape }, q.family.clone());
                    row(ui, msg!("Shape"), |ui| pick(ui, "post-shape", &mut now, &uprights));
                    if now.1 != q.family || (now.1.is_none() && now.0 != q.shape) {
                        (q.shape, q.family) = now;
                    }
                    if q.family.is_none() {
                        let round = q.shape == PartShape::Circle;
                        row(ui, if round { msg!("Diameter") } else { msg!("Width (across)") }, |ui| length(ui, &mut q.width));
                        if !round {
                            row(ui, msg!("Depth (along)"), |ui| length(ui, &mut q.depth));
                        }
                    }
                });
                if q.family.is_some() {
                    hint(
                        ui,
                        msg!(
                            "A family shapes it, standing on its origin. The railing sets the family's Height parameter to the height each one has where it stands."
                        ),
                    );
                }
                if q.kind == PostKind::Baluster && q.family.is_some() {
                    let says = if q.grows == Grows::Top { msg!("Top block") } else { msg!("Bottom block") };
                    folded(ui, msg!("On a tread"), says, |ui| {
                        let ends = [(Grows::Bottom, t("Bottom block").to_string()), (Grows::Top, t("Top block").to_string())];
                        row(ui, msg!("Longer balusters grow at"), |ui| pick(ui, "baluster-grows", &mut q.grows, &ends));
                    });
                }
                // A newel at the start or the end is a post of its own, ticked to stand there.
                if q.kind != PostKind::Post {
                    (q.start_family, q.end_family) = (None, None);
                }
                let says = q.bottom.clone().unwrap_or_else(|| msg!("Floor or stair").to_string());
                folded(ui, msg!("Bottom"), &says, |ui| {
                    if q.kind == PostKind::Post {
                        q.bottom = None;
                        row(ui, msg!("Stands on"), |ui| {
                            ui.label(t("Floor or stair"));
                        });
                    } else {
                        row(ui, msg!("Stands on"), |ui| pick(ui, "post-bottom", &mut q.bottom, &refs(msg!("Floor or stair"))));
                    }
                    row(ui, msg!("Bottom offset"), |ui| length(ui, &mut q.bottom_offset));
                });
                let says = q.top.clone().unwrap_or_else(|| msg!("Top of the railing").to_string());
                folded(ui, msg!("Top"), &says, |ui| {
                    row(ui, msg!("Goes up to"), |ui| pick(ui, "post-top", &mut q.top, &refs(msg!("Top of the railing"))));
                    row(ui, msg!("Top offset"), |ui| length(ui, &mut q.top_offset));
                    // How far a newel runs past the rails that end in it.
                    if post {
                        let was = q.past.unwrap_or(POST_PAST);
                        let mut now = was;
                        row(ui, msg!("Height above the rail"), |ui| {
                            ui.add_enabled_ui(self.rails.iter().any(|r| r.at_posts == AtPosts::Stops), |ui| length(ui, &mut now))
                                .response
                                .on_hover_text(t("How far the post stands above a rail that stops at it"));
                        });
                        if now != was {
                            q.past = Some(now.max(0.0));
                        }
                    }
                });
                hint(ui, msg!("Up to a rail means up to the bottom of that rail. Plus offsets move up, minus offsets move down."));
                section(ui, msg!("Spacing"), |ui| {
                    let by = SpaceBy::of(q);
                    if !post {
                        let mut now = by;
                        row(ui, msg!("Space by"), |ui| pick(ui, "baluster-space-by", &mut now, &SpaceBy::all()));
                        if now != by {
                            now.set(q);
                        }
                    }
                    let by = SpaceBy::of(q);
                    if !post && by == SpaceBy::PerTread {
                        row(ui, msg!("Balusters per tread"), |ui| {
                            let field = ui.add(DragValue::new(&mut q.per_tread).range(1..=bimcraft_core::railings::MAX_PER_TREAD));
                            named(ui, field);
                        });
                    } else if !post {
                        let places = [
                            (Placing::Spread, t("Spread evenly").to_string()),
                            (Placing::Start, t("From the start").to_string()),
                            (Placing::Centre, t("From the centre").to_string()),
                            (Placing::End, t("From the end").to_string()),
                        ];
                        row(ui, msg!("Placing"), |ui| pick(ui, "baluster-placing", &mut q.justify, &places));
                        if q.justify != Placing::Spread || q.single {
                            row(ui, msg!("Pattern offset"), |ui| length(ui, &mut q.shift));
                        }
                    }
                    let label = match by {
                        _ if placed => None,
                        _ if post => Some(msg!("Most space between")),
                        SpaceBy::Distance => Some(msg!("Space between")),
                        SpaceBy::PerTread => Some(msg!("Space between on landings")),
                        SpaceBy::One => None,
                    };
                    if let Some(label) = label {
                        row(ui, label, |ui| length(ui, &mut q.spacing));
                    }
                    if post && !placed {
                        let mut ends = !q.skip_ends;
                        row(ui, msg!("At the start and end"), |ui| {
                            if ui.checkbox(&mut ends, "").changed() {
                                q.skip_ends = !ends;
                            }
                        });
                        let mut landings = !q.skip_landings;
                        row(ui, msg!("Where landings start, turn and end"), |ui| {
                            if ui.checkbox(&mut landings, "").changed() {
                                q.skip_landings = !landings;
                            }
                        });
                        let mut on = q.steps > 0;
                        row(ui, msg!("Line up with steps"), |ui| {
                            if ui.checkbox(&mut on, "").changed() {
                                q.steps = if on { 2 } else { 0 };
                            }
                        });
                        if on {
                            row(ui, msg!("On every … step"), |ui| {
                                let field = ui.add(DragValue::new(&mut q.steps).range(1..=50));
                                named(ui, field);
                            });
                            row(ui, msg!("On the first and last step of each flight"), |ui| {
                                ui.checkbox(&mut q.flight_ends, "");
                            });
                        }
                    }
                    row(ui, msg!("Side offset"), |ui| length(ui, &mut q.offset));
                });
                if post && !placed {
                    hint(
                        ui,
                        msg!(
                            "Posts go at the ends, at corners and where landings start, turn and end. Between them they are no more than this far apart. On a stair they can stand on every few steps instead: the count starts again after each post."
                        ),
                    );
                } else if !post {
                    hint(ui, SpaceBy::of(q).about());
                }
                ui.add_space(6.0);
                grid(ui, "Material", |ui| {
                    row(ui, msg!("Material"), |ui| pick(ui, "post-material", &mut q.material, &materials));
                });
                part_params(ui, m, if post { "railingpost" } else { "railingbaluster" }, Scope::Type, &mut q.params);
            }
            Some(Which::Panel) => {
                let Some(pn) = &mut self.panel else { return };
                section(ui, msg!("Shape"), |ui| {
                    row(ui, msg!("Thickness"), |ui| length(ui, &mut pn.thickness));
                    let mut welded = pn.mesh.is_some();
                    row(ui, msg!("Welded wire mesh"), |ui| {
                        ui.checkbox(&mut welded, "").on_hover_text(t("Wires welded to each other, in place of a sheet"));
                    });
                    if welded != pn.mesh.is_some() {
                        pn.mesh = welded.then_some(WireMesh { wire: 5.0, across: 50.0, up: 50.0 });
                    }
                    if let Some(x) = &mut pn.mesh {
                        row(ui, msg!("Wire thickness"), |ui| length(ui, &mut x.wire));
                        row(ui, msg!("Wire spacing across"), |ui| length(ui, &mut x.across));
                        row(ui, msg!("Wire spacing up"), |ui| length(ui, &mut x.up));
                    }
                });
                section(ui, msg!("Bottom"), |ui| {
                    row(ui, msg!("Height above floor"), |ui| length(ui, &mut pn.bottom));
                });
                section(ui, msg!("Top"), |ui| {
                    row(ui, msg!("Goes up to"), |ui| pick(ui, "panel-top", &mut pn.top, &refs(msg!("Top of the railing"))));
                    row(ui, msg!("Gap at the top"), |ui| length(ui, &mut pn.top_gap));
                });
                folded(ui, msg!("Sides"), "", |ui| {
                    row(ui, msg!("Gap at the posts"), |ui| length(ui, &mut pn.side_gap));
                    row(ui, msg!("Side offset"), |ui| length(ui, &mut pn.offset));
                });
                hint(ui, msg!("There is one panel between each pair of posts."));
                ui.add_space(6.0);
                grid(ui, "Material", |ui| {
                    row(ui, msg!("Material"), |ui| pick(ui, "panel-material", &mut pn.material, &materials));
                });
                part_params(ui, m, "railingpanel", Scope::Type, &mut pn.params);
            }
            None if pass(ui) != Pass::Folded => {
                shown(ui, true);
                ui.add_space(6.0);
                ui.label(tf("Railing height: {}", &[&m.length(railings::built_height(m, &self.draft()))]));
                ui.add_space(6.0);
                ui.label(t("Pick a part on the left or in a drawing to change it."));
                hint(ui, msg!("How the rails connect at a landing, and how the railing shows on plans, are in Type Properties."));
            }
            None => {}
        }
        // A rail renamed keeps what stands on it and goes up to it.
        if let Some((from, to)) = renamed {
            for q in &mut self.posts {
                for end in [&mut q.bottom, &mut q.top] {
                    if end.as_deref() == Some(from.as_str()) {
                        *end = Some(to.clone());
                    }
                }
            }
            if let Some(pn) = &mut self.panel
                && pn.top.as_deref() == Some(from.as_str())
            {
                pn.top = Some(to);
            }
        }
    }

    /// The colour a part shows in, in the drawings: the one picked in the accent, the one whose row is under the pointer
    /// part of the way to it.
    fn ink(&self, m: &Model, w: Which) -> Color32 {
        let c = self.colour(m, w);
        if self.hovered == Some(w) && self.selected != Some(w) { mix(c, canvas_pal().accent, 0.55) } else { c }
    }

    /// The drawings: the railing on a level floor, up a stair with a landing, and cut across, the first two at one scale and
    /// the cut at a larger one of its own. A click on a part picks it. `detail` is whether the cut leaves its plain stretch
    /// out, which its label's menu sets.
    fn preview(&mut self, ui: &mut Ui, m: &Arc<Model>, size: egui::Vec2, detail: &mut bool) {
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let d = self.kept.of(m, &self.draft());
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 6.0, crate::canvas::color(bimcraft_core::render::PAPER));
        p.rect_stroke(rect, 6.0, Stroke::new(1.0, pal().border), egui::StrokeKind::Inside);
        // Under each drawing its name; over them all, the railing's height.
        let (caption, head, pad) = (24.0, 22.0, 16.0);
        let room = Rect::from_min_max(rect.min + vec2(pad, head), rect.max - vec2(pad, caption));
        let cut_wide = (room.width() * 0.2).clamp(150.0, 230.0);
        let sides = Rect::from_min_max(room.min, pos2(room.right() - cut_wide - pad, room.bottom()));
        let cut = Rect::from_min_max(pos2(room.right() - cut_wide, room.top()), room.max);
        let ground_ink = Stroke::new(1.0, canvas_pal().border);
        let ground_fill = mix(crate::canvas::color(bimcraft_core::render::PAPER), canvas_pal().border, 0.35);
        let font = egui::FontId::proportional(11.0);
        // The two side views at one scale, each on the bottom of its half of the room.
        let wide = |v: &drawn::View| v.max[0] - v.min[0];
        let high = |v: &drawn::View| v.max[1] - v.min[1].min(0.0) + 150.0;
        let gap = 40.0;
        let k = (f64::from(sides.width() - gap) / (wide(&d.level) + wide(&d.stair)).max(1.0))
            .min(f64::from(sides.height()) / high(&d.level).max(high(&d.stair)).max(1.0));
        let free = sides.width() - gap - ((wide(&d.level) + wide(&d.stair)) * k) as f32;
        let mut hits: Vec<(Rect, &drawn::View, egui::Pos2, f64)> = Vec::new();
        let mut left = sides.left() + free / 3.0;
        for (v, name) in [(&d.level, msg!("Level floor")), (&d.stair, msg!("Stair and landing"))] {
            let w = (wide(v) * k) as f32;
            let lowest = v.min[1].min(0.0) - 150.0;
            let origin = pos2(left - (v.min[0] * k) as f32, sides.bottom() + (lowest * k) as f32);
            let at = |q: drawn::Q| pos2(origin.x + (q[0] * k) as f32, origin.y - (q[1] * k) as f32);
            // What it stands on, down to the drawing's foot.
            let mut under: Vec<egui::Pos2> = v.ground.iter().map(|&q| at(q)).collect();
            if let (Some(first), Some(last)) = (under.first().copied(), under.last().copied()) {
                under.extend([pos2(last.x, sides.bottom()), pos2(first.x, sides.bottom())]);
                let mut mesh = egui::Mesh::default();
                let plan: Vec<P2> = under.iter().map(|q| P2(f64::from(q.x), f64::from(q.y))).collect();
                for q in &under {
                    mesh.colored_vertex(*q, ground_fill);
                }
                for [a, b, c] in bimcraft_core::geom::triangulate(&plan) {
                    mesh.add_triangle(a as u32, b as u32, c as u32);
                }
                p.add(egui::Shape::mesh(mesh));
                p.add(egui::Shape::closed_line(under, ground_ink));
            }
            self.paint(&p, m, v, &at, k);
            if name == "Level floor" {
                self.spots.clear();
                for s in &v.shapes {
                    if self.spots.iter().all(|(w, _)| *w != s.which) {
                        let (lo, hi) = s.form.bounds();
                        self.spots.push((s.which, at([(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0])));
                    }
                }
            }
            let area = Rect::from_min_max(pos2(left - 8.0, sides.top()), pos2(left + w + 8.0, sides.bottom()));
            hits.push((area, v, origin, k));
            p.text(
                pos2(left + w / 2.0, room.bottom() + 6.0),
                egui::Align2::CENTER_TOP,
                t(name).to_uppercase(),
                font.clone(),
                canvas_pal().muted,
            );
            left += w + gap + free / 3.0;
        }
        // The cut: the whole height, or with its plain stretch left out, so what is left is larger.
        let v = &d.section;
        let left_out = d.plain.filter(|_| *detail);
        let (lo, hi) = left_out.unwrap_or((0.0, 0.0));
        let lowest = -180.0;
        let seen_high = v.max[1].max(d.top) - (hi - lo) - lowest;
        let across = (v.max[0] - v.min[0]).max(300.0);
        let broken = if left_out.is_some() { 16.0 } else { 0.0 };
        let ks = (f64::from(cut.height() - broken) / (seen_high * 1.04)).min(f64::from(cut.width() - 60.0) / across);
        let middle = cut.center().x - (((v.max[0] + v.min[0]) / 2.0) * ks) as f32;
        let foot = cut.bottom() + (lowest * ks) as f32;
        // A height on the screen: under the break as it is, over it moved down by what is left out.
        let up = |z: f64| {
            if left_out.is_none() || z <= lo {
                foot - (z * ks) as f32
            } else if z >= hi {
                foot - ((z - (hi - lo)) * ks) as f32 - broken
            } else {
                foot - (lo * ks) as f32 - (((z - lo) / (hi - lo)) as f32) * broken
            }
        };
        let at = |q: drawn::Q| pos2(middle + (q[0] * ks) as f32, up(q[1]));
        let slab = Rect::from_min_max(pos2(cut.left() + 10.0, foot), pos2(cut.right() - 30.0, cut.bottom()));
        p.rect_filled(slab, 0.0, ground_fill);
        p.rect_stroke(slab, 0.0, ground_ink, egui::StrokeKind::Inside);
        self.paint(&p, m, v, &at, ks);
        if left_out.is_some() {
            // The break: the stretch between its two marks is paper, and each mark a line with a kink in it.
            let (x0, x1) = (at([v.min[0], 0.0]).x - 14.0, at([v.max[0], 0.0]).x + 14.0);
            let (top, bottom) = (up(hi), up(lo));
            p.rect_filled(
                Rect::from_min_max(pos2(x0, top + 1.0), pos2(x1, bottom - 1.0)),
                0.0,
                crate::canvas::color(bimcraft_core::render::PAPER),
            );
            for y in [top, bottom] {
                let c = (x0 + x1) / 2.0;
                let kink =
                    vec![pos2(x0, y), pos2(c - 7.0, y), pos2(c - 2.5, y - 5.0), pos2(c + 2.5, y + 5.0), pos2(c + 7.0, y), pos2(x1, y)];
                p.add(egui::Shape::line(kink, Stroke::new(1.2, canvas_pal().muted)));
            }
        }
        // The railing's height, measured beside the cut.
        let x = cut.right() - 16.0;
        let dim = Stroke::new(1.0, canvas_pal().muted);
        p.line_segment([pos2(x, up(0.0)), pos2(x, up(d.top))], dim);
        for y in [up(0.0), up(d.top)] {
            p.line_segment([pos2(x - 4.0, y), pos2(x + 4.0, y)], dim);
        }
        let said = p.layout_no_wrap(m.length(d.top), font.clone(), canvas_pal().muted);
        let middle_y = (up(0.0) + up(d.top)) / 2.0;
        let mut text = egui::epaint::TextShape::new(pos2(x + 4.0, middle_y + said.size().x / 2.0), said, canvas_pal().muted);
        text.angle = -std::f32::consts::FRAC_PI_2;
        p.add(text);
        hits.push((cut, v, pos2(middle, foot), ks));
        p.text(
            pos2(rect.left() + pad, rect.top() + 6.0),
            egui::Align2::LEFT_TOP,
            tf("Railing height: {}", &[&m.length(d.top)]),
            egui::FontId::proportional(12.0),
            canvas_pal().text,
        );
        // Picks: the smallest part under the click, so a baluster in front of a panel is the baluster's.
        let response = ui.interact(rect, UiId::unique("railing-preview"), Sense::click());
        response.widget_info(|| WidgetInfo::labeled(Role::Unknown, true, "Railing preview"));
        if response.clicked()
            && let Some(click) = response.interact_pointer_pos()
            && let Some((area, v, origin, k)) = hits.iter().find(|(area, ..)| area.contains(click))
        {
            let cut_view = area == &cut;
            let x = f64::from(click.x - origin.x) / k;
            // A height in the cut, back through the break.
            let z = if !cut_view || left_out.is_none() || click.y >= up(lo) {
                f64::from(origin.y - click.y) / k
            } else if click.y <= up(hi) {
                f64::from(origin.y - broken - click.y) / k + (hi - lo)
            } else {
                (lo + hi) / 2.0
            };
            self.selected = v.pick([x, z], 3.0 / k).or(self.selected);
        }
        // The cut's name, and with it how much of it shows: a quiet choice, kept from one railing to the next.
        let label = Rect::from_min_max(pos2(cut.left() - pad, room.bottom() + 1.0), pos2(cut.right(), rect.bottom() - 1.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(label).layout(Layout::top_down(egui::Align::Center)), |ui| {
            let now = if left_out.is_some() { msg!("Detail") } else { msg!("Full") };
            let words = format!("{} · {}", t("Section").to_uppercase(), t(now));
            let quiet = egui::Button::new(RichText::new(words).size(11.0).color(canvas_pal().muted)).frame(false);
            let button = egui::containers::menu::MenuButton::from_button(quiet).ui(ui, |ui| {
                if ui.radio(!*detail, t("Full")).on_hover_text(t("The whole height, every rail in its place")).clicked() {
                    *detail = false;
                    ui.close();
                }
                let can = d.plain.is_some();
                let tip = if can {
                    t("Leaves the plain stretch out at a break line, so the rails and the gaps show larger")
                } else {
                    t("There is no plain stretch to leave out: something is at every height.")
                };
                if ui
                    .add_enabled(can, egui::RadioButton::new(*detail, t("Detail")))
                    .on_hover_text(tip)
                    .on_disabled_hover_text(tip)
                    .clicked()
                {
                    *detail = true;
                    ui.close();
                }
            });
            let at = button.0.rect;
            arrow(ui.painter(), pos2(at.right() + 8.0, at.center().y), true, canvas_pal().muted);
        });
    }

    /// One drawing's shapes painted, each point where `at` puts it, `k` pixels to the millimetre.
    fn paint(&self, p: &egui::Painter, m: &Model, v: &drawn::View, at: &dyn Fn(drawn::Q) -> egui::Pos2, k: f64) {
        for s in &v.shapes {
            let c = self.ink(m, s.which);
            match &s.form {
                drawn::Form::Poly(ps) => {
                    let ps: Vec<egui::Pos2> = ps.iter().map(|&q| at(q)).collect();
                    // Thin things keep a pixel and a half, so a baluster shows at any scale.
                    let b = Rect::from_points(&ps);
                    if b.width() < 1.5 || b.height() < 1.5 {
                        p.rect_filled(Rect::from_center_size(b.center(), b.size().max(vec2(1.5, 1.5))), 0.0, c);
                    } else {
                        p.add(egui::Shape::convex_polygon(ps, c, Stroke::NONE));
                    }
                }
                drawn::Form::Line(ps, w) => {
                    p.add(egui::Shape::line(ps.iter().map(|&q| at(q)).collect(), Stroke::new(((w * k) as f32).max(1.5), c)));
                }
                drawn::Form::Tris(ts) => {
                    let mut mesh = egui::Mesh::default();
                    for t in ts {
                        let first = mesh.vertices.len() as u32;
                        for &q in t {
                            mesh.colored_vertex(at(q), c);
                        }
                        mesh.add_triangle(first, first + 1, first + 2);
                    }
                    p.add(egui::Shape::mesh(mesh));
                }
                drawn::Form::Disc(q, r) => {
                    p.circle_filled(at(*q), ((r * k) as f32).max(1.5), c);
                }
            }
        }
    }
}

impl BimApp {
    pub(crate) fn open_railing_editor(&mut self, name: &str) {
        self.railing_editor = RailingEditor::new(&self.session.model, name).map(Box::new);
    }

    /// Edit Railing, while it's open: the drawings over the parts and the picked part's parameters.
    pub(crate) fn railing_editor_window(&mut self, ctx: &Context) {
        let Some(mut d) = self.railing_editor.take() else { return };
        let model = Arc::clone(&self.session.model);
        let (mut ok, mut cancel, mut apply) = (false, false, false);
        let mut detail = self.railing_section_detail;
        let title = tf("Edit Railing: {}", &[&d.name]);
        // As tall as the main window has room for: the drawings take what the parts and the parameters leave.
        let tall = (crate::popup::room(ctx).y - 190.0).clamp(LOWEST, TALLEST);
        let lower = LOWER.min(tall - DRAWINGS);
        let r = Modal::new(UiId::unique("railing-structure"), &title)
            .icon(crate::icons::Icon::Railing)
            .width(WIDTH)
            .min_height(tall + 90.0)
            .show(ctx, |ui| {
                crate::popup::body(ui, |ui| {
                    let wide = ui.available_width();
                    d.preview(ui, &model, vec2(wide, tall - lower - 8.0), &mut detail);
                    ui.add_space(8.0);
                    ui.horizontal_top(|ui| {
                        let column = |ui: &mut Ui, width: f32, add: &mut dyn FnMut(&mut Ui)| {
                            ui.allocate_ui_with_layout(vec2(width, lower), Layout::top_down(egui::Align::Min), |ui| {
                                ui.set_min_size(vec2(width, lower));
                                ui.set_max_size(vec2(width, lower));
                                add(ui);
                            });
                        };
                        column(ui, PARTS, &mut |ui| d.parts(ui, &model));
                        ui.separator();
                        let rest = (ui.available_width() - 4.0).max(300.0);
                        column(ui, rest, &mut |ui| {
                            let (name, kind) = match d.selected {
                                Some(Which::Rail(i)) => (d.rails.get(i).map(|r| r.name.clone()), msg!("Rail")),
                                Some(Which::Post(i)) => (
                                    d.posts.get(i).map(|q| q.name.clone()),
                                    if d.posts.get(i).is_some_and(|q| q.kind == PostKind::Post) { msg!("Post") } else { msg!("Baluster") },
                                ),
                                Some(Which::Panel) => (None, msg!("Panel")),
                                None => (None, msg!("Whole Railing")),
                            };
                            // The part's name and its kind, painted: its row in the list is what carries its name.
                            let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
                            let named = ui.painter().text(
                                line.left_center(),
                                egui::Align2::LEFT_CENTER,
                                name.unwrap_or_else(|| t(kind).to_string()),
                                egui::FontId::proportional(17.0),
                                pal().text,
                            );
                            if d.selected.is_some() && d.selected != Some(Which::Panel) {
                                ui.painter().text(
                                    pos2(named.right() + 10.0, line.center().y + 1.0),
                                    egui::Align2::LEFT_CENTER,
                                    t(kind).to_uppercase(),
                                    egui::FontId::proportional(10.5),
                                    pal().accent_ink,
                                );
                            }
                            let under = (lower - 26.0 - 8.0).max(120.0);
                            ui.horizontal_top(|ui| {
                                for (to, width, salt) in
                                    [(Pass::Common, PARAMETERS, "railing-parameters"), (Pass::Folded, 0.0, "railing-folded")]
                                {
                                    let width = if width > 0.0 { width } else { (ui.available_width() - 4.0).max(200.0) };
                                    ui.allocate_ui_with_layout(vec2(width, under), Layout::top_down(egui::Align::Min), |ui| {
                                        ui.set_min_size(vec2(width, under));
                                        ui.set_max_size(vec2(width, under));
                                        ScrollArea::vertical().id_salt(salt).max_height(under).auto_shrink([false, false]).show(ui, |ui| {
                                            set_pass(ui, to);
                                            d.parameters(ui, &model);
                                            set_pass(ui, Pass::All);
                                        });
                                    });
                                    if to == Pass::Common {
                                        ui.add_space(10.0);
                                    }
                                }
                            });
                        });
                    });
                    typeprops::error(ui, d.error.as_deref());
                });
                crate::popup::footer(ui, |ui| {
                    (ok, cancel, apply) = typeprops::foot(ui);
                });
            });
        self.railing_section_detail = detail;
        if ok || apply {
            let params = json!({"category": "railing", "name": d.name, "rails": d.rails, "posts": d.saved_posts(), "panel": d.panel});
            let done = self.run_for_type("type", params, &mut d.error);
            ok &= done;
            if done && let Some(open) = &mut self.type_dialog {
                open.refresh(&self.session.model);
            }
        }
        if !(ok || cancel || r.should_close()) {
            self.railing_editor = Some(d);
        }
    }
}

/// Edit Hosts' picking: a click adds a stair, a ramp or a floor to the railing's hosts, or takes one out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HostPick {
    Add,
    Remove,
}

/// Edit Hosts: the railing whose hosts are being picked, and what a click does now (none: it selects as ever).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct HostEdit {
    pub(crate) railing: bimcraft_core::model::Id,
    pub(crate) pick: Option<HostPick>,
}

/// The first stair, ramp or floor among `found`: what a pick of them makes a railing's host.
pub(crate) fn host_among(m: &bimcraft_core::model::Model, found: &[bimcraft_core::model::Id]) -> Option<bimcraft_core::model::Id> {
    use bimcraft_core::model::Element;
    found.iter().copied().find(|id| matches!(m.elements.get(*id), Some(Element::Stair(_) | Element::Ramp(_) | Element::Floor(_))))
}

impl BimApp {
    /// The one railing selected.
    fn railing_selected(&self) -> Option<bimcraft_core::model::Id> {
        match self.selection.as_slice() {
            [id] if matches!(self.session.model.elements.get(*id), Some(bimcraft_core::model::Element::Railing(_))) => Some(*id),
            _ => None,
        }
    }

    /// The hosts of the railing whose hosts are being edited, lit as the selection is.
    pub(crate) fn railing_hosts_lit(&self) -> Vec<bimcraft_core::model::Id> {
        let Some(e) = self.railing_hosts else { return Vec::new() };
        let m = &self.session.model;
        match m.elements.get(e.railing) {
            Some(bimcraft_core::model::Element::Railing(rl)) => railings::hosts(rl).into_iter().filter_map(|g| m.elements.id(g)).collect(),
            _ => Vec::new(),
        }
    }

    /// What the status bar asks while hosts are picked.
    pub(crate) fn railing_hosts_prompt(&self) -> Option<&'static str> {
        match self.railing_hosts?.pick? {
            HostPick::Add => Some(msg!(
                "Add Host: click a stair, ramp, floor, roof or toposolid. The railing will stand on it. Click Add again to stop."
            )),
            HostPick::Remove => {
                Some(msg!("Remove Host: click a highlighted host. The railing will stop following it. Click Remove again to stop."))
            }
        }
    }

    /// Add or Remove picking: the first stair, ramp or floor among `found` joins the railing's hosts or leaves them, and
    /// the railing stays selected. Whether a pick was taken so.
    pub(crate) fn railing_host_pick_up(&mut self, found: &[bimcraft_core::model::Id]) -> bool {
        let Some(HostEdit { railing, pick: Some(pick) }) = self.railing_hosts else { return false };
        if let Some(host) = host_among(&self.session.model, found) {
            let key = if pick == HostPick::Add { "add" } else { "remove" };
            self.run("railing_hosts", json!({"id": railing, key: [host]}));
        }
        self.selection = vec![railing];
        true
    }

    /// The Modify tab's Railing panel: Edit Hosts for the one railing selected; while it's on, Add, Remove and Finish.
    pub(crate) fn railing_panel(&mut self, ui: &mut Ui) {
        use crate::icons::Icon;
        if self.railing_hosts.is_some_and(|e| !self.session.model.elements.contains_key(e.railing)) {
            self.railing_hosts = None;
        }
        match self.railing_hosts {
            Some(mut edit) => {
                if !crate::ribbon::listing() {
                    self.mode_shown = ui.ctx().cumulative_pass_nr();
                }
                crate::ribbon::panel(ui, msg!("Railing Hosts"), |ui| {
                    let tip = msg!("Add: click the stairs, floors and other hosts the railing should stand on");
                    if crate::big_button(ui, Icon::AddToGroup, msg!("Add"), edit.pick == Some(HostPick::Add), tip).clicked() {
                        edit.pick = (edit.pick != Some(HostPick::Add)).then_some(HostPick::Add);
                    }
                    let tip = msg!("Remove: click a highlighted host to take it away from the railing");
                    if crate::big_button(ui, Icon::RemoveFromGroup, msg!("Remove"), edit.pick == Some(HostPick::Remove), tip).clicked() {
                        edit.pick = (edit.pick != Some(HostPick::Remove)).then_some(HostPick::Remove);
                    }
                    let tip = msg!("Finish: stop editing the hosts");
                    let finished = crate::finish_button(ui, msg!("Finish"), tip).clicked();
                    self.railing_hosts = (!finished).then_some(edit);
                    if finished {
                        self.selection = vec![edit.railing];
                    }
                })
            }
            None => {
                let Some(id) = self.railing_selected() else { return };
                crate::ribbon::panel(ui, msg!("Railing"), |ui| {
                    let tip = msg!("Edit Path: draw the line the railing follows again, in plan");
                    if crate::big_button(ui, Icon::Railing, msg!("Edit Path"), false, tip).clicked() {
                        self.edit_railing_path(id);
                    }
                    let tip = msg!("Edit Hosts: pick the stairs, ramps, floors, roofs and toposolids the railing stands on");
                    if crate::big_button(ui, Icon::Railing, msg!("Edit Hosts"), false, tip).clicked() {
                        self.railing_hosts = Some(HostEdit { railing: id, pick: Some(HostPick::Add) });
                    }
                });
            }
        }
    }
}

/// The plane Edit Path draws a railing's line on in the 3D view: the top of the first floor or roof it stands on, else
/// its level, as high as its base offset.
pub(crate) fn path_plane(m: &Model, id: bimcraft_core::model::Id) -> Option<bimcraft_core::walls::Plane> {
    let Some(bimcraft_core::model::Element::Railing(rl)) = m.elements.get(id) else { return None };
    let hosted = railings::hosts(rl).into_iter().filter_map(|g| m.elements.id(g)).find_map(|h| m.sketch_plane(h));
    Some(hosted.unwrap_or_else(|| bimcraft_core::walls::Plane::flat(m.elevation(rl.level) + rl.base_offset)))
}

/// The project's parameters for `category` of `scope` (a part's type or its own), each a row: text typed, a number or a
/// length dragged, yes or no ticked. Left as it was, a value is not set.
pub(crate) fn part_params(ui: &mut Ui, m: &Model, category: &str, scope: Scope, values: &mut BTreeMap<String, Value>) -> bool {
    let list: Vec<(&String, &bimcraft_core::model::ProjectParameter)> =
        m.parameters.iter().filter(|(_, p)| p.scope == scope && p.categories.iter().any(|c| c == category)).collect();
    if list.is_empty() {
        return false;
    }
    let mut changed = false;
    folded(ui, msg!("Parameters"), "", |ui| {
        for (name, p) in list {
            row(ui, name, |ui| {
                let now = values.get(name.as_str()).cloned();
                let next = match p.kind {
                    ParameterKind::YesNo => {
                        let mut on = now.as_ref().and_then(Value::as_bool).unwrap_or(false);
                        ui.checkbox(&mut on, "").changed().then(|| json!(on))
                    }
                    ParameterKind::Text | ParameterKind::Key | ParameterKind::Image => {
                        let mut text = now.as_ref().and_then(Value::as_str).unwrap_or_default().to_string();
                        ui.add(TextEdit::singleline(&mut text).desired_width(190.0)).changed().then(|| json!(text))
                    }
                    ParameterKind::Length => {
                        let mut x = now.as_ref().and_then(Value::as_f64).unwrap_or(0.0);
                        length(ui, &mut x);
                        (Some(x) != now.as_ref().and_then(Value::as_f64) && (now.is_some() || x != 0.0)).then(|| json!(x))
                    }
                    _ => {
                        let mut x = now.as_ref().and_then(Value::as_f64).unwrap_or(0.0);
                        let whole = p.kind == ParameterKind::Integer;
                        let r =
                            ui.add(DragValue::new(&mut x).speed(if whole { 1.0 } else { 0.1 }).fixed_decimals(if whole { 0 } else { 2 }));
                        r.changed().then(|| json!(x))
                    }
                };
                if let Some(v) = next {
                    values.insert(name.clone(), v);
                    changed = true;
                }
            });
        }
    });
    changed
}

/// A railing type's own rows in Type Properties: how its rails connect where the line steps, how far the higher runs on,
/// how much higher a straight section may be, and how its plans show it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RailingRows {
    connection: String,
    extension: String,
    extra: String,
    plan: [String; 3],
    line_visible: String,
    line_hidden: String,
}

/// The connections, as the core names each and as it reads: where the rail is over a landing.
const CONNECTIONS: [(Transition, &str); 4] = [
    (Transition::Continuous, msg!("Follows the Slope")),
    (Transition::Gooseneck, msg!("Steps Up at the Flight (Level, Low)")),
    (Transition::Raised, msg!("Steps Down at the Flight (Level, High)")),
    (Transition::Separate, msg!("Separate Rails, Overlapping")),
];

/// A type's line style as it reads: its name, or "(Default)" for none.
const DEFAULT_STYLE: &str = msg!("(Default)");

impl RailingRows {
    pub(crate) fn new(m: &Model, ty: &RailingType) -> RailingRows {
        let way = |w: bimcraft_core::model::PlanShow| {
            crate::stairtype::plan_ways().into_iter().find(|(x, _)| *x == w).map(|(_, l)| t_(l)).unwrap_or_default()
        };
        let style = |s: &str| if s.is_empty() { t(DEFAULT_STYLE).to_string() } else { s.to_string() };
        RailingRows {
            connection: CONNECTIONS.iter().find(|(c, _)| *c == ty.transition).map(|(_, l)| t_(l)).unwrap_or_default(),
            extension: m.field(ty.extension),
            extra: m.field(ty.extra),
            plan: [way(ty.plan.below), way(ty.plan.same), way(ty.plan.above)],
            line_visible: style(&ty.line_visible),
            line_hidden: style(&ty.line_hidden),
        }
    }

    /// Its rows under `group`: the connection and the straight sections under Construction, the plans under Graphics.
    pub(crate) fn rows(&mut self, tb: &mut typeprops::Table, group: &str, m: &Model) {
        match group {
            "Construction" => {
                let options: Vec<String> = CONNECTIONS.iter().map(|(_, l)| t_(l)).collect();
                tb.pick(t("Rail Connection"), &mut self.connection, &options);
                tb.text(t("Rail Runs On By"), &mut self.extension, m.units.name());
                tb.text(t("Allowed Extra Height"), &mut self.extra, m.units.name());
            }
            "Graphics" => {
                let ways: Vec<String> = crate::stairtype::plan_ways().into_iter().map(|(_, l)| t_(l)).collect();
                for (label, way) in
                    [msg!("On the Level Below"), msg!("On Its Own Level"), msg!("On the Level Above")].into_iter().zip(&mut self.plan)
                {
                    tb.pick(t(label), way, &ways);
                }
                let styles: Vec<String> = std::iter::once(t(DEFAULT_STYLE).to_string()).chain(m.line_styles.keys().cloned()).collect();
                tb.pick(t("Visible Lines"), &mut self.line_visible, &styles);
                tb.pick(t("Hidden Lines"), &mut self.line_hidden, &styles);
            }
            _ => {}
        }
    }

    /// The `type` command's parameters for its rows, or why a length isn't one.
    pub(crate) fn params(&self, p: &mut serde_json::Value, units: Units) -> Result<(), String> {
        let connection = CONNECTIONS.iter().find(|(_, l)| t_(l) == self.connection).map_or(Transition::Continuous, |(c, _)| *c);
        p["transition"] = json!(connection);
        for (key, label, typed) in
            [("extension", msg!("Rail Runs On By"), &self.extension), ("extra", msg!("Allowed Extra Height"), &self.extra)]
        {
            p[key] = json!(units.parse(typed).ok_or_else(|| tf("{}: `{}` is not a length", &[t(label), typed]))?);
        }
        let way = |typed: &str| crate::stairtype::plan_ways().into_iter().find(|(_, l)| t_(l) == typed).map(|(w, _)| w).unwrap_or_default();
        p["plan"] = json!({"below": way(&self.plan[0]), "same": way(&self.plan[1]), "above": way(&self.plan[2])});
        let style = |s: &str| if s == t(DEFAULT_STYLE) { String::new() } else { s.to_string() };
        p["line_visible"] = json!(style(&self.line_visible));
        p["line_hidden"] = json!(style(&self.line_hidden));
        Ok(())
    }
}

/// A label as the interface reads it, owned.
fn t_(label: &str) -> String {
    t(label).to_string()
}

/// What Tab goes to next of a railing's parts under the cursor (`list`) after `now`: the one after it, and past the last,
/// none, the whole railing again.
pub(crate) fn next_part(now: Option<&(Id, PartAt)>, id: Id, list: &[PartAt]) -> Option<(Id, PartAt)> {
    let at = now.filter(|(of, _)| *of == id).and_then(|(_, at)| list.iter().position(|x| x == at));
    let next = at.map_or(0, |i| i + 1);
    list.get(next).map(|a| (id, a.clone()))
}

/// The railing alone selected, if one is.
pub(crate) fn railing_alone(m: &Model, selection: &[Id]) -> Option<Id> {
    match selection {
        &[id] if matches!(m.elements.get(id), Some(Element::Railing(_))) => Some(id),
        _ => None,
    }
}

/// The part of a railing Tab picked (`picked`, while its railing alone is `selection`), marked: its edges as `screen`
/// puts them on the view, lit.
pub(crate) fn mark_part(
    p: &egui::Painter,
    m: &Model,
    picked: Option<&(Id, PartAt)>,
    selection: &[Id],
    screen: impl Fn([f64; 3]) -> Option<egui::Pos2>,
) {
    let Some((id, at)) = picked.filter(|(id, _)| selection == [*id]) else { return };
    let Some(Element::Railing(rl)) = m.elements.get(*id) else { return };
    let color = crate::curtain::picked_part_color();
    for line in railings::part_edges(m, rl, at) {
        let pts: Vec<egui::Pos2> = line.into_iter().filter_map(&screen).collect();
        if pts.len() >= 2 {
            p.add(egui::Shape::line(pts, Stroke::new(2.5, color)));
        }
    }
}

/// What a part of a railing is called in Properties: its kind, its name and which it is along the railing.
fn part_title(at: &PartAt) -> String {
    let kind = match at.kind {
        RailingPartKind::Rail => t("Rail"),
        RailingPartKind::Post => t("Post"),
        RailingPartKind::Baluster => t("Baluster"),
        RailingPartKind::Panel => t("Panel"),
    };
    let n = (at.index + 1).to_string();
    if at.name.is_empty() { format!("{kind} {n}") } else { format!("{kind}: {} {n}", at.name) }
}

impl BimApp {
    /// Tab over the railing that is selected, `list` its parts under the cursor: the next of them picked, its
    /// Properties shown; past the last, the whole railing again. Whether it did.
    pub(crate) fn railing_tab(&mut self, id: Id, list: &[PartAt]) -> bool {
        if list.is_empty() {
            return false;
        }
        self.railing_part = next_part(self.railing_part.as_ref(), id, list);
        self.selection = vec![id];
        true
    }

    /// A right click where `at` finds a point of railing `rl` in plan: a post is offered there, if the railing is selected alone
    /// and its type has posts.
    pub(crate) fn right_click_railing(&mut self, m: &Model, at: impl FnOnce(&bimcraft_core::model::Railing) -> Option<P2>) {
        self.railing_post_at = railing_alone(m, &self.selection).and_then(|id| {
            let Some(Element::Railing(rl)) = m.elements.get(id) else { return None };
            let posts = m.types.railing.get(&rl.type_name)?.posts.iter().any(|p| p.kind == PostKind::Post);
            Some((id, at(rl).filter(|_| posts)?))
        });
    }

    /// Add Post Here: one more post where the railing was right clicked, picked for its Properties.
    pub(crate) fn add_railing_post(&mut self) {
        let Some((id, at)) = self.railing_post_at.take() else { return };
        let posts = |m: &Model| -> Vec<PartAt> {
            let Some(Element::Railing(rl)) = m.elements.get(id) else { return Vec::new() };
            let all = railings::parts(m, rl).into_iter().map(|p| p.at);
            all.filter(|p| p.kind == RailingPartKind::Post).collect()
        };
        let before = posts(&self.session.model);
        if self.run("railing_part", json!({"id": id, "add": {"at": [at.0, at.1]}})).is_some() {
            self.selection = vec![id];
            self.railing_part = posts(&self.session.model).into_iter().find(|p| !before.contains(p)).map(|p| (id, p));
        }
    }

    /// Delete with a part of a railing picked: that part left out of the railing's pattern, the railing kept.
    pub(crate) fn delete_railing_part(&mut self) -> bool {
        let Some((id, at)) = self.railing_part.take() else { return false };
        self.run("railing_part", json!({"id": id, "part": at, "exclude": true}));
        true
    }

    /// Each landing railing `id` crosses, a group of the palette: how its rails go there and by what fittings, as its type says or
    /// its own. Worked out once for the model as it is.
    fn railing_landings(&mut self, ui: &mut Ui, model: &Arc<Model>, id: Id, rl: &bimcraft_core::model::Railing) {
        let m = model.as_ref();
        let kept = self.railing_landings.take().filter(|k| k.id == id && Weak::ptr_eq(&k.model, &Arc::downgrade(model)));
        let kept = kept.unwrap_or_else(|| Landings { model: Arc::downgrade(model), id, at: railings::landings(m, rl) });
        let mut change: Option<Value> = None;
        let group = msg!("Landings");
        let open = !self.collapsed.contains(group);
        if !kept.at.is_empty() && crate::properties::group_header(ui, t(group), open) && !self.collapsed.remove(group) {
            self.collapsed.insert(group);
        }
        // Up a core several stand one over another: each by how high it is.
        for (n, (host, landing, _, z)) in kept.at.iter().enumerate().filter(|_| open) {
            let own = rl.junctions.iter().find(|j| (j.host, j.landing) == (*host, *landing));
            ui.horizontal(|ui| {
                ui.add_space(8.0);
                ui.label(tf("Landing {} at {}", &[&(n + 1).to_string(), &m.with_unit(*z)]));
            });
            let mut pick = |ui: &mut Ui, label: &'static str, key: &str, now: Option<Value>, all: &[(Value, &str)]| {
                let by_type = t("By type");
                let shown = all.iter().find(|(v, _)| Some(v) == now.as_ref()).map_or(by_type, |(_, l)| l);
                let name = ui.label(t(label));
                let combo = egui::ComboBox::from_id_salt(("railing-landing", key, host, landing));
                let combo = combo.selected_text(shown).width(ui.available_width()).truncate().show_ui(ui, |ui| {
                    if ui.selectable_label(now.is_none(), by_type).clicked() {
                        change = Some(json!({"id": id, "host": host, "landing": landing, key: null}));
                    }
                    for (v, label) in all {
                        if ui.selectable_label(now.as_ref() == Some(v), *label).clicked() {
                            change = Some(json!({"id": id, "host": host, "landing": landing, key: v}));
                        }
                    }
                });
                combo.response.labelled_by(name.id).on_hover_text(shown);
                ui.end_row();
            };
            crate::properties::grid(ui, ("railing-landing", n), |ui| {
                let ways: Vec<(Value, &str)> = CONNECTIONS.iter().map(|(v, l)| (json!(v), t(l))).collect();
                pick(ui, msg!("Rails"), "transition", own.and_then(|j| j.transition).map(|v| json!(v)), &ways);
                let fittings = [(json!(Fitting::Eased), t("Curved fitting")), (json!(Fitting::Mitred), t("Mitered"))];
                pick(ui, msg!("Fittings"), "fitting", own.and_then(|j| j.fitting).map(|v| json!(v)), &fittings);
            });
        }
        self.railing_landings = Some(kept);
        if let Some(c) = change {
            self.run("railing_junction", c);
        }
    }

    /// Properties of the part of a railing Tab picked: delete it, its height (a post's or a baluster's), how far a rail
    /// runs on past its ends, its own material, its values of parameters, or back to what its type makes. With the railing
    /// alone selected and parts of it deleted, a button to put them back.
    pub(crate) fn railing_part_panel(&mut self, ui: &mut Ui, model: &Arc<Model>) {
        let m = model.as_ref();
        if self.railing_part.as_ref().is_some_and(|(id, _)| self.selection != [*id]) {
            self.railing_part = None;
        }
        let Some((id, at)) = self.railing_part.clone() else {
            let Some(id) = railing_alone(m, &self.selection) else { return };
            let Some(Element::Railing(rl)) = m.elements.get(id) else { return };
            let gone = rl.parts.iter().filter(|e| e.excluded).count();
            if gone > 0 && ui.button(tf("Put Back Deleted Parts ({})", &[&gone.to_string()])).clicked() {
                let of = railings::hand::edits_of(&rl.parts, &railings::made(m, rl));
                let gone: Vec<PartAt> =
                    of.into_iter().filter(|(_, i)| rl.parts.get(*i).is_some_and(|e| e.excluded)).map(|(at, _)| at).collect();
                self.run("railing_part", json!({"id": id, "parts": gone, "exclude": false}));
            }
            if rl.host.is_some() || !rl.hosts.is_empty() {
                self.railing_landings(ui, model, id, rl);
            }
            ui.add(egui::Label::new(RichText::new(t("Press Tab over a part to pick it alone.")).small().color(pal().muted)).wrap());
            ui.separator();
            return;
        };
        let Some(Element::Railing(rl)) = m.elements.get(id) else { return };
        let made = railings::made(m, rl);
        let edit = railings::hand::edits_of(&rl.parts, &made)
            .get(&at)
            .and_then(|i| rl.parts.get(*i))
            .map(|e| railings::hand::carried(e, &at))
            .unwrap_or_default();
        let Some(piece) = railings::parts(m, rl).into_iter().find(|p| p.at == at) else { return };
        ui.label(RichText::new(part_title(&at)).strong());
        let sub = bimcraft_core::graphics::sub(at.kind.category()).map_or(at.kind.category(), |x| x.name);
        let (class, kind, user) = railings::ifc_class(at.kind);
        let ifc = format!("{class}.{}", user.unwrap_or(kind));
        ui.label(RichText::new(tf("Category: Railings > {}, in IFC {}", &[t(sub), &ifc])).small().color(pal().muted));
        let mut changes: Option<Value> = None;
        crate::properties::grid(ui, "railing-part", |ui| {
            match at.kind {
                RailingPartKind::Post | RailingPartKind::Baluster => {
                    let now = match &piece.piece {
                        Piece::Prism(ring, bottom, top) => ring.first().map_or(0.0, |q| top.at(*q) - bottom.at(*q)),
                        Piece::Tube(g) => g.b[2] - g.a[2],
                        Piece::Upright(u) => u.height,
                        Piece::Sweep { .. } | Piece::Mesh { .. } => 0.0,
                    };
                    let mut h = now;
                    ui.label(t("Height"));
                    ui.vertical(|ui| {
                        length(ui, &mut h);
                        if edit.height.is_some() && ui.small_button(t("As in the type")).clicked() {
                            changes = Some(json!({"height": null}));
                        }
                    });
                    ui.end_row();
                    if (h - now).abs() > 1e-6 && h > 0.0 {
                        changes = Some(json!({"height": h}));
                    }
                    if at.kind == RailingPartKind::Post {
                        let mut along = edit.moved;
                        ui.label(t("Moved along the railing"));
                        length(ui, &mut along);
                        ui.end_row();
                        if (along - edit.moved).abs() > 1e-6 {
                            changes = Some(json!({"move": along}));
                        }
                    }
                }
                RailingPartKind::Rail => {
                    for (key, label, now) in [
                        ("extend_start", msg!("Extend at the start"), edit.extend_start),
                        ("extend_end", msg!("Extend at the end"), edit.extend_end),
                    ] {
                        let mut x = now;
                        ui.label(t(label));
                        length(ui, &mut x);
                        ui.end_row();
                        if (x - now).abs() > 1e-6 && x >= 0.0 {
                            changes = Some(json!({ key: x }));
                        }
                    }
                }
                RailingPartKind::Panel => {}
            }
            ui.label(t("Material"));
            let by_type = made.iter().find(|p| p.at == at).map(|p| p.material.clone()).unwrap_or_default();
            let none = t("None").to_string();
            let shown = edit
                .material
                .clone()
                .unwrap_or_else(|| if by_type.is_empty() { tf("By type ({})", &[&none]) } else { tf("By type ({})", &[&by_type]) });
            egui::ComboBox::from_id_salt("railing-part-material").selected_text(shown).width(ui.available_width()).truncate().show_ui(
                ui,
                |ui| {
                    if ui.selectable_label(edit.material.is_none(), t("By type")).clicked() {
                        changes = Some(json!({"material": null}));
                    }
                    for name in m.materials.keys() {
                        if ui.selectable_label(edit.material.as_deref() == Some(name.as_str()), name).clicked() {
                            changes = Some(json!({"material": name}));
                        }
                    }
                },
            );
            ui.end_row();
        });
        let mut values = edit.params.clone();
        if part_params(ui, m, at.kind.category(), Scope::Instance, &mut values) {
            let mut sent = serde_json::Map::new();
            for (k, v) in &values {
                if edit.params.get(k) != Some(v) {
                    sent.insert(k.clone(), v.clone());
                }
            }
            changes = Some(json!({"params": sent}));
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button(t("Delete from Pattern")).clicked() {
                changes = Some(json!({"exclude": true}));
            }
            if !edit.is_empty() && ui.button(t("As in the Type")).clicked() {
                changes = Some(json!({"reset": true}));
            }
        });
        ui.separator();
        if let Some(mut c) = changes {
            c["id"] = json!(id);
            c["part"] = json!(at);
            let gone = c.get("exclude").and_then(Value::as_bool) == Some(true);
            self.run("railing_part", c);
            if gone {
                self.railing_part = None;
            }
        }
    }
}
