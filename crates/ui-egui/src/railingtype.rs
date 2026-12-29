//! Edit Railing: a railing type's rails, posts, balusters and panel, in three columns. On the left the parts, added with
//! the buttons over them and listed by kind; in the middle the picked part's parameters, by section (shape, bottom, top,
//! placing, material); on the right a preview, a side view of two bays and a cut across them, where a click picks a part.
//! OK or Apply puts them on the type (`type`). Also Edit Hosts and Edit Path, for one railing selected.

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

/// The window's size: fixed, so it does not move as parts are picked; its columns are as tall as it is.
const WIDTH: f32 = 1160.0;
const HEIGHT: f32 = 600.0;
/// The parts' column and the parameters' column; the preview has the rest.
const PARTS: f32 = 250.0;
const PARAMETERS: f32 = 390.0;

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
    error: Option<String>,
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

/// How long the preview's side view is, mm: two bays of the posts' spacing, or 2.4 m.
fn sample_length(posts: &[PostPart]) -> f64 {
    posts.iter().filter(|p| p.kind == PostKind::Post && p.spacing > 0.0).map(|p| p.spacing * 2.0).reduce(f64::min).unwrap_or(2400.0)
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
        ui.add(field);
    });
}

/// A drop-down of `options`, by what each reads as.
fn pick<T: Clone + PartialEq>(ui: &mut Ui, salt: &str, value: &mut T, options: &[(T, String)]) {
    let now = options.iter().find(|(v, _)| v == value).map(|(_, l)| l.clone()).unwrap_or_default();
    egui::ComboBox::from_id_salt(("railing-edit", salt)).selected_text(now).width(190.0).show_ui(ui, |ui| {
        for (v, l) in options {
            if ui.selectable_label(v == value, l).clicked() {
                *value = v.clone();
            }
        }
    });
}

/// A section of the parameters: its name over a grid of rows.
fn section(ui: &mut Ui, title: &str, rows: impl FnOnce(&mut Ui)) {
    ui.add_space(6.0);
    ui.label(RichText::new(t(title)).strong());
    ui.separator();
    grid(ui, title, rows);
}

/// Rows that need no name over them; `id` tells them from the other sections'.
fn grid(ui: &mut Ui, id: &str, rows: impl FnOnce(&mut Ui)) {
    Grid::new(("railing-section", id)).num_columns(2).min_col_width(150.0).spacing(vec2(10.0, 6.0)).show(ui, rows);
}

/// A row of a section: its label, and what it holds.
fn row(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui)) {
    ui.label(t(label));
    add(ui);
    ui.end_row();
}

/// A line of help under a section, in small grey letters.
fn hint(ui: &mut Ui, text: &str) {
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

/// A profile's outline `ring` filled with `colour`, each point of it where `at` puts it.
fn filled(ring: &[(f64, f64)], colour: Color32, at: impl Fn(f64, f64) -> egui::Pos2) -> egui::Mesh {
    let mut mesh = egui::Mesh::default();
    for &(a, b) in ring {
        mesh.colored_vertex(at(a, b), colour);
    }
    let plan: Vec<P2> = ring.iter().map(|&(a, b)| P2(a, b)).collect();
    for [a, b, c] in bimcraft_core::geom::triangulate(&plan) {
        mesh.add_triangle(a as u32, b as u32, c as u32);
    }
    mesh
}

impl RailingEditor {
    pub(crate) fn new(m: &Model, name: &str) -> Option<RailingEditor> {
        let t = m.types.railing.get(name)?;
        let (rails, posts, panel) = railings::stack(t);
        let selected = (!rails.is_empty()).then_some(Which::Rail(0));
        Some(RailingEditor { name: name.to_string(), rails, posts, panel, transition: t.transition, selected, error: None })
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
        let base = match at {
            PostStand::Start => "Start Post",
            PostStand::End => "End Post",
            PostStand::Landings => "Landing Post",
            PostStand::Corners => "Corner Post",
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
        p.name = Self::fresh(base, self.posts.iter().map(|p| p.name.clone()));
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

    /// The left column: the Add buttons, and the parts by kind, each with a button to remove it.
    fn parts(&mut self, ui: &mut Ui) {
        Grid::new("railing-add").num_columns(2).spacing(vec2(6.0, 6.0)).show(ui, |ui| {
            let wide = vec2((PARTS - 14.0) / 2.0, 24.0);
            if ui.add_sized(wide, egui::Button::new(t("+ Rail"))).on_hover_text(t("Add a rail")).clicked() {
                self.add_rail();
            }
            let one = self.posts.iter().any(usual);
            let full = one && railings::posts::free(&self.posts).is_empty();
            let post = ui.add_enabled_ui(!full, |ui| ui.add_sized(wide, egui::Button::new(t("+ Post"))));
            let tip = match (full, one) {
                (true, _) => t("The start, the end, the landings and the corners each have a kind of post already."),
                (false, true) => t("Add another kind of post, such as a bigger one at the foot of the stairs"),
                (false, false) => t("Add posts"),
            };
            if post.inner.on_hover_text(tip).on_disabled_hover_text(tip).clicked() {
                self.add_post(PostKind::Post);
            }
            ui.end_row();
            if ui.add_sized(wide, egui::Button::new(t("+ Baluster"))).on_hover_text(t("Add balusters")).clicked() {
                self.add_post(PostKind::Baluster);
            }
            let panel = ui.add_enabled_ui(self.panel.is_none(), |ui| ui.add_sized(wide, egui::Button::new(t("+ Panel"))));
            if panel
                .inner
                .on_hover_text(t("Add a panel between the posts"))
                .on_disabled_hover_text(t("A railing has one panel between each pair of posts."))
                .clicked()
            {
                self.add_panel();
            }
            ui.end_row();
        });
        ui.add_space(6.0);
        let mut gone = None;
        let room = (ui.available_height() - 40.0).max(120.0);
        ScrollArea::vertical().id_salt("railing-parts").max_height(room).auto_shrink([false, false]).show(ui, |ui| {
            let rails: Vec<(Which, String)> = self.rails.iter().enumerate().map(|(i, r)| (Which::Rail(i), r.name.clone())).collect();
            let of = |kind: PostKind| -> Vec<(Which, String)> {
                self.posts.iter().enumerate().filter(|(_, p)| p.kind == kind).map(|(i, p)| (Which::Post(i), p.name.clone())).collect()
            };
            let panel: Vec<(Which, String)> = self.panel.iter().map(|_| (Which::Panel, t("Panel").to_string())).collect();
            for (title, items) in [
                (msg!("Rails"), rails),
                (msg!("Posts"), of(PostKind::Post)),
                (msg!("Balusters"), of(PostKind::Baluster)),
                (msg!("Panel"), panel),
            ] {
                ui.label(RichText::new(format!("{} ({})", t(title), items.len())).strong());
                if items.is_empty() {
                    ui.label(RichText::new(t("None")).color(pal().muted));
                }
                for (w, name) in items {
                    ui.horizontal(|ui| {
                        if crate::icon_button(ui, crate::icons::Icon::Close, &tf("Remove {}", &[&name])).clicked() {
                            gone = Some(w);
                        }
                        let label = if name.is_empty() { t("(no name)").to_string() } else { name };
                        if ui.selectable_label(self.selected == Some(w), label).clicked() {
                            self.selected = Some(w);
                        }
                    });
                }
                ui.add_space(6.0);
            }
        });
        if let Some(w) = gone {
            self.remove(w);
        }
        ui.horizontal(|ui| {
            let copyable = matches!(self.selected, Some(Which::Rail(_) | Which::Post(_)));
            if ui.add_enabled(copyable, egui::Button::new(t("Duplicate"))).clicked() {
                self.duplicate();
            }
            if ui.add_enabled(self.selected.is_some(), egui::Button::new(t("Remove"))).clicked()
                && let Some(w) = self.selected
            {
                self.remove(w);
            }
        });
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
                ui.heading(tf("Rail: {}", &[&r.name]));
                let was = r.name.clone();
                section(ui, msg!("General"), |ui| {
                    row(ui, msg!("Name"), |ui| {
                        if ui.add(TextEdit::singleline(&mut r.name).desired_width(190.0)).lost_focus() && r.name != was {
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
                section(ui, msg!("Posts"), |ui| {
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
                section(ui, msg!("Purpose"), |ui| {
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
                section(ui, msg!("Past the Stair"), |ui| {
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
                section(ui, msg!("Connections"), |ui| {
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
                section(ui, msg!("Ends"), |ui| {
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
                ui.heading(if post { tf("Post: {}", &[&q.name]) } else { tf("Baluster: {}", &[&q.name]) });
                section(ui, msg!("General"), |ui| {
                    row(ui, msg!("Name"), |ui| {
                        ui.add(TextEdit::singleline(&mut q.name).desired_width(190.0));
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
                    hint(ui, msg!("This kind stands only there. The other posts stand everywhere else."));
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
                    section(ui, msg!("On a tread"), |ui| {
                        let ends = [(Grows::Bottom, t("Bottom block").to_string()), (Grows::Top, t("Top block").to_string())];
                        row(ui, msg!("Longer balusters grow at"), |ui| pick(ui, "baluster-grows", &mut q.grows, &ends));
                    });
                }
                if q.kind == PostKind::Post {
                    let others: Vec<(Option<RailProfile>, String)> = std::iter::once((None, t("Same as posts").to_string()))
                        .chain(uprights.iter().filter(|((_, f), _)| f.is_some()).map(|((_, f), label)| (f.clone(), label.clone())))
                        .collect();
                    let [start, end] = [PostStand::Start, PostStand::End].map(|x| taken(x).is_none());
                    if others.len() > 1 && !placed && (start || end) {
                        section(ui, msg!("Newels"), |ui| {
                            if start {
                                row(ui, msg!("Start newel"), |ui| pick(ui, "post-start", &mut q.start_family, &others));
                            }
                            if end {
                                row(ui, msg!("End newel"), |ui| pick(ui, "post-end", &mut q.end_family, &others));
                            }
                        });
                    }
                } else {
                    (q.start_family, q.end_family) = (None, None);
                }
                section(ui, msg!("Bottom"), |ui| {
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
                section(ui, msg!("Top"), |ui| {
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
                            ui.add(DragValue::new(&mut q.per_tread).range(1..=bimcraft_core::railings::MAX_PER_TREAD));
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
                                ui.add(DragValue::new(&mut q.steps).range(1..=50));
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
                ui.heading(t("Panel"));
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
                section(ui, msg!("Sides"), |ui| {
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
            None => {
                ui.add_space(20.0);
                ui.label(t("Pick a part on the left or in the picture to change it."));
                hint(ui, msg!("How the rails connect at a landing, and how the railing shows on plans, are in Type Properties."));
            }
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

    /// The right column: a side view of two bays and a cut across them; a click on a part picks it.
    fn preview(&mut self, ui: &mut Ui, m: &Model, size: egui::Vec2) {
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 0.0, crate::canvas::color(bimcraft_core::render::PAPER));
        p.rect_stroke(rect, 0.0, Stroke::new(1.0, pal().border), egui::StrokeKind::Inside);
        let (t, sections) = railings::profiled(m, &self.draft());
        let along = sample_length(&self.posts);
        let pieces = railings::build(
            m,
            &t,
            &sections,
            vec![(P2(0.0, 0.0), 0.0), (P2(along, 0.0), 0.0)],
            &railings::Ground::none(),
            false,
            railings::Hand::default(),
        )
        .0;
        let top = railings::built_height(m, &self.draft()).max(100.0);
        let across = 400.0;
        let room = Rect::from_min_max(rect.min + vec2(24.0, 30.0), rect.max - vec2(24.0, 30.0));
        let k = ((room.width() as f64 - 40.0) / (along + across)).min(room.height() as f64 / (top * 1.1));
        // Its ground under the middle of the room, the drawing as high as it needs.
        let ground = (room.center().y + (top * 1.1 * k) as f32 / 2.0).min(room.bottom());
        let ex = |s: f64| room.left() + (s * k) as f32;
        let sx = |o: f64| room.right() - (across / 2.0 * k) as f32 - (o * k) as f32;
        let z = |h: f64| ground - (h * k) as f32;
        let line = Stroke::new(1.0, canvas_pal().border);
        p.line_segment([pos2(ex(0.0) - 10.0, ground), pos2(ex(along) + 10.0, ground)], line);
        p.line_segment([pos2(sx(across / 2.0), ground), pos2(sx(-across / 2.0), ground)], line);
        let font = egui::FontId::proportional(11.0);
        let label = |at: f32, text: &str| {
            p.text(pos2(at, ground + 4.0), egui::Align2::CENTER_TOP, crate::lang::t(text), font.clone(), canvas_pal().muted)
        };
        label(ex(along / 2.0), msg!("Side view"));
        label(sx(0.0), msg!("Cut across"));
        let mut hits: Vec<(Rect, Which)> = Vec::new();
        let mut draw = |r: Rect, w: Which, round: bool| {
            let c = self.colour(m, w);
            if round && r.width() > 2.0 {
                p.circle_filled(r.center(), r.width() / 2.0, c);
            } else {
                p.rect_filled(r, 0.0, c);
            }
            hits.push((r.expand(2.0), w));
        };
        // A family's form as its triangles, flat, each point where `at` puts it.
        let flat = |u: &railings::uprights::Upright, w: Which, at: &dyn Fn([f64; 3]) -> egui::Pos2| {
            let colour = self.colour(m, w);
            let mut mesh = egui::Mesh::default();
            for t in u.mesh().0 {
                let first = mesh.vertices.len() as u32;
                for q in t {
                    mesh.colored_vertex(at(q), colour);
                }
                mesh.add_triangle(first, first + 1, first + 2);
            }
            let bounds = mesh.calc_bounds();
            p.add(egui::Shape::mesh(mesh));
            bounds
        };
        let mut formed: Vec<(Rect, Which)> = Vec::new();
        for part in &pieces {
            let (s0, s1, z0, z1) = match &part.piece {
                Piece::Upright(u) => {
                    formed.push((flat(u, part.which, &|q| pos2(ex(q[0]), z(q[2]))).expand(2.0), part.which));
                    continue;
                }
                Piece::Tube(g) => {
                    let r = g.width / 2.0;
                    (g.a[0].min(g.b[0]) - r, g.a[0].max(g.b[0]) + r, g.a[2].min(g.b[2]) - r, g.a[2].max(g.b[2]) + r)
                }
                Piece::Sweep { path, depth, .. } => {
                    let (lo, hi) = path.iter().fold((f64::MAX, f64::MIN), |(lo, hi), q| (lo.min(q[0]), hi.max(q[0])));
                    let (zl, zh) = path.iter().fold((f64::MAX, f64::MIN), |(lo, hi), q| (lo.min(q[2]), hi.max(q[2])));
                    (lo, hi, zl - depth / 2.0, zh + depth / 2.0)
                }
                Piece::Mesh { wires, .. } => {
                    for (ring, bottom, top) in wires {
                        let (lo, hi) = ring.iter().fold((f64::MAX, f64::MIN), |(lo, hi), q| (lo.min(q.0), hi.max(q.0)));
                        draw(Rect::from_min_max(pos2(ex(lo), z(top.z)), pos2(ex(hi), z(bottom.z))), part.which, false);
                    }
                    continue;
                }
                Piece::Prism(ring, bottom, top) => {
                    let (lo, hi) = ring.iter().fold((f64::MAX, f64::MIN), |(lo, hi), q| (lo.min(q.0), hi.max(q.0)));
                    (lo, hi, bottom.z, top.z)
                }
            };
            draw(Rect::from_min_max(pos2(ex(s0), z(z1)), pos2(ex(s1), z(z0))), part.which, false);
        }
        let mut shaped: Vec<(Rect, Which)> = Vec::new();
        for (i, r) in t.rails.iter().enumerate() {
            let d = railings::rail_depth(r);
            let middle = r.offset + sections.get(i).and_then(Option::as_ref).map_or(0.0, |s| s.across);
            let rc = Rect::from_min_max(pos2(sx(middle + r.width / 2.0), z(r.height)), pos2(sx(middle - r.width / 2.0), z(r.height - d)));
            match sections.get(i).and_then(Option::as_ref) {
                // A profile's outlines as it is drawn, looking along the railing (its left on the cut's left).
                Some(sec) => {
                    let colour = self.colour(m, Which::Rail(i));
                    for ring in &sec.rings {
                        let at = |a: f64, b: f64| pos2(sx(middle + a), z(r.height - d / 2.0 + b));
                        p.add(egui::Shape::mesh(filled(ring, colour, at)));
                    }
                    shaped.push((rc.expand(2.0), Which::Rail(i)));
                }
                None => draw(rc, Which::Rail(i), r.shape == PartShape::Circle),
            }
        }
        let rail_named = |n: &Option<String>| n.as_ref().and_then(|n| t.rails.iter().find(|r| &r.name == n));
        for (i, q) in t.posts.iter().enumerate() {
            // The first of a family's, as it stands, looking along the railing.
            let first = pieces.iter().find(|p| p.which == Which::Post(i) && matches!(p.piece, Piece::Upright(_))).map(|p| &p.at);
            if let Some(first) = first {
                for part in pieces.iter().filter(|p| p.at == *first) {
                    if let Piece::Upright(u) = &part.piece {
                        formed.push((flat(u, part.which, &|q| pos2(sx(q[1]), z(q[2]))).expand(2.0), part.which));
                    }
                }
                continue;
            }
            let bottom = match (q.kind, rail_named(&q.bottom)) {
                (PostKind::Baluster, Some(r)) => r.height + q.bottom_offset,
                _ => q.bottom_offset,
            };
            let up = rail_named(&q.top).map_or(top + q.top_offset, |r| r.height - railings::rail_depth(r) + q.top_offset);
            let rc = Rect::from_min_max(pos2(sx(q.offset + q.width / 2.0), z(up)), pos2(sx(q.offset - q.width / 2.0), z(bottom)));
            draw(rc, Which::Post(i), false);
        }
        if let Some(pn) = &self.panel {
            let up = rail_named(&pn.top).map_or(top, |r| r.height - railings::rail_depth(r)) - pn.top_gap;
            let rc =
                Rect::from_min_max(pos2(sx(pn.offset + pn.thickness / 2.0), z(up)), pos2(sx(pn.offset - pn.thickness / 2.0), z(pn.bottom)));
            draw(rc, Which::Panel, false);
        }
        hits.extend(shaped);
        hits.extend(formed);
        // The picked rail's profile large, or the first there is: the cut is too small to tell its shape by.
        let picked = match self.selected {
            Some(Which::Rail(i)) => Some(i),
            _ => None,
        };
        let large = picked.into_iter().chain(0..t.rails.len()).find_map(|i| Some((t.rails.get(i)?, i, sections.get(i)?.as_ref()?)));
        if let Some((r, i, sec)) = large {
            let d = railings::rail_depth(r);
            let area = Rect::from_min_size(pos2(rect.right() - 170.0, rect.top() + 30.0), vec2(150.0, 130.0));
            // No nearer the drawing than its text.
            let area = Rect::from_min_max(area.min, pos2(area.right(), area.bottom().min(z(top) - 24.0)));
            if area.height() > 40.0 && r.width > 0.0 && d > 0.0 {
                let k = (f64::from(area.width()) / r.width).min(f64::from(area.height()) / d);
                let at = |a: f64, b: f64| pos2(area.center().x - (a * k) as f32, area.center().y - (b * k) as f32);
                let colour = self.colour(m, Which::Rail(i));
                for ring in &sec.rings {
                    p.add(egui::Shape::mesh(filled(ring, colour, at)));
                }
                // Its origin, which the height and the offset place.
                let origin = at(-sec.across, d / 2.0 - sec.top);
                let ink = Stroke::new(1.5, canvas_pal().text);
                p.line_segment([origin - vec2(6.0, 0.0), origin + vec2(6.0, 0.0)], ink);
                p.line_segment([origin - vec2(0.0, 6.0), origin + vec2(0.0, 6.0)], ink);
                p.text(pos2(area.center().x, area.bottom() + 4.0), egui::Align2::CENTER_TOP, &r.name, font.clone(), canvas_pal().muted);
            }
        }
        p.text(
            pos2(rect.left() + 10.0, rect.top() + 8.0),
            egui::Align2::LEFT_TOP,
            tf("Railing height: {}", &[&m.length(railings::built_height(m, &self.draft()))]),
            egui::FontId::proportional(12.0),
            canvas_pal().text,
        );
        // Picks: the smallest under the click, so a baluster in front of a panel is the baluster's.
        let response = ui.interact(rect, UiId::unique("railing-preview"), Sense::click());
        response.widget_info(|| WidgetInfo::labeled(Role::Unknown, true, "Railing preview"));
        if response.clicked()
            && let Some(at) = response.interact_pointer_pos()
        {
            self.selected = hits
                .iter()
                .filter(|(r, _)| r.contains(at))
                .min_by(|a, b| a.0.area().total_cmp(&b.0.area()))
                .map(|(_, w)| *w)
                .or(self.selected);
        }
    }
}

impl BimApp {
    pub(crate) fn open_railing_editor(&mut self, name: &str) {
        self.railing_editor = RailingEditor::new(&self.session.model, name);
    }

    /// Edit Railing, while it's open: three columns of one fixed size.
    pub(crate) fn railing_editor_window(&mut self, ctx: &Context) {
        let Some(mut d) = self.railing_editor.take() else { return };
        let model = Arc::clone(&self.session.model);
        let (mut ok, mut cancel, mut apply) = (false, false, false);
        let title = tf("Edit Railing: {}", &[&d.name]);
        let r = Modal::new(UiId::unique("railing-structure"), &title)
            .icon(crate::icons::Icon::Railing)
            .width(WIDTH)
            .min_height(HEIGHT + 90.0)
            .show(ctx, |ui| {
                crate::popup::body(ui, |ui| {
                    // As tall as the window has room for, less the error line: the same whatever is picked.
                    let tall = (ui.available_height() - 30.0).max(HEIGHT);
                    ui.horizontal_top(|ui| {
                        let column = |ui: &mut Ui, width: f32, add: &mut dyn FnMut(&mut Ui)| {
                            ui.allocate_ui_with_layout(vec2(width, tall), Layout::top_down(egui::Align::Min), |ui| {
                                ui.set_min_size(vec2(width, tall));
                                ui.set_max_size(vec2(width, tall));
                                add(ui);
                            });
                        };
                        column(ui, PARTS, &mut |ui| d.parts(ui));
                        ui.separator();
                        column(ui, PARAMETERS, &mut |ui| {
                            ScrollArea::vertical().id_salt("railing-parameters").max_height(tall).auto_shrink([false, false]).show(
                                ui,
                                |ui| {
                                    d.parameters(ui, &model);
                                },
                            );
                        });
                        ui.separator();
                        let rest = (ui.available_width() - 4.0).max(200.0);
                        column(ui, rest, &mut |ui| {
                            d.preview(ui, &model, vec2(rest, tall - 30.0));
                            ui.label(RichText::new(t("Click a part in the picture to change it.")).small().color(pal().muted));
                        });
                    });
                    typeprops::error(ui, d.error.as_deref());
                });
                crate::popup::footer(ui, |ui| {
                    (ok, cancel, apply) = typeprops::foot(ui);
                });
            });
        if ok || apply {
            let params = json!({"category": "railing", "name": d.name, "rails": d.rails, "posts": d.posts, "panel": d.panel});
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
    section(ui, msg!("Parameters"), |ui| {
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
