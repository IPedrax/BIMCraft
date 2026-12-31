//! Manage > Materials: the project's library in three columns. On the left the materials, the user's favorites starred, with
//! New (Custom or a standard colour), Duplicate and Delete, and those the selected elements are made of marked; in the middle how the one picked looks: its colour, the foreground
//! and background patterns of its surfaces and its cut, its texture; on the right its cube and its parameters. Every change is
//! a `material` command, tried on a draft of the project ([`Draft`]) that the window shows; OK runs them all on the project as one
//! undo step, and Cancel drops them.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use bimcraft_core::cowork::{self, Place};
use bimcraft_core::engine::Session;
use bimcraft_core::favorites::{self, Favorites};
use bimcraft_core::ids::Id;
use bimcraft_core::material_use::Used;
use bimcraft_core::materials::{BUILT_IN, CATEGORY, CUBE_VIEW, cube};
use bimcraft_core::model::{Material, Model, ParameterKind, Pattern, PatternLayer};
use bimcraft_core::priority;
use bimcraft_core::render::{pattern_shows_in_section, pattern_swatch};
use bimcraft_core::standard_colors::{self, Collection, Kept};
use bimcraft_core::texture::{FILL_MAX_BYTES, FILL_MAX_SIDE, Kind as TextureKind, Sampler, Texture};
use bimcraft_i18n::msg;
use egui::{
    Align, Button, Color32, ColorImage, ComboBox, Context, Grid, Id as UiId, Layout, Mesh, Painter, Pos2, Rect, Response, RichText, Role,
    ScrollArea, Sense, Shape, Slider, Stroke, StrokeKind, TextEdit, TextureHandle, TextureOptions, Ui, WidgetInfo, pos2, vec2,
};
use serde_json::{Value, json};

use crate::lang::{self, t, tf};
use crate::popup::Modal;
use crate::properties::{number, parameter_text, parameter_value};
use crate::style::pal;
use crate::{BimApp, Status};

/// The widths of the window and of its outer columns, points.
const WIDTH: f32 = 1032.0;
const LIST: f32 = 218.0;
const SIDE: f32 = 326.0;
/// The cube's side, pixels.
const CUBE: usize = 150;
/// The height of the box the cube turns in.
const BOX: f32 = 231.0;
/// A row of the list of materials, and of a drop-down of patterns.
const ROW: f32 = 32.0;

/// Each pattern as the Materials window names it.
/// How wide the middle column's labels stand, for its fields to line up.
const LABEL: f32 = 155.0;

const PATTERNS: [(Pattern, &str); 10] = [
    (Pattern::None, "None"),
    (Pattern::Solid, msg!("Solid Fill")),
    (Pattern::Diagonal, msg!("Diagonal")),
    (Pattern::Crosshatch, msg!("Crosshatch")),
    (Pattern::Horizontal, msg!("Horizontal")),
    (Pattern::Vertical, msg!("Vertical")),
    (Pattern::Grid, msg!("Square Grid")),
    (Pattern::Brick, "Brick"),
    (Pattern::Concrete, "Concrete"),
    (Pattern::Insulation, "Insulation"),
];

/// A kind of texture, as the Materials window names it.
pub(crate) fn texture_name(k: TextureKind) -> &'static str {
    use TextureKind::*;
    match k {
        Brick => "Brick",
        Block => msg!("Block"),
        Boards => msg!("Boards"),
        Concrete => "Concrete",
        Plaster => "Plaster",
        Tile => msg!("Tile"),
        Roof => "Roof Tiles",
        Fabric => "Fabric",
        Metal => "Metal",
        Insulation => "Insulation",
        Image => msg!("Picture"),
    }
}

fn pattern_name(p: Pattern) -> &'static str {
    PATTERNS.iter().find(|(q, _)| *q == p).map_or("None", |(_, n)| n)
}

/// A material's name, the parameter values it held and those values as typed.
type TypedValues = (String, BTreeMap<String, Value>, BTreeMap<String, String>);
/// A material's name, its physical properties (density, mass_per_m2, grade) and those fields as typed.
type TypedPhysical = (String, f64, f64, Option<String>, [String; 3]);

/// The project as the window's changes would leave it: a session of its own over the project's model, and the commands run there,
/// which OK runs on the project.
struct Draft {
    /// The project's model the draft was made of.
    base: Arc<Model>,
    scratch: Session,
    commands: Vec<(&'static str, Value)>,
}

impl Draft {
    fn new(base: &Arc<Model>) -> Draft {
        let mut scratch = Session::new();
        scratch.reset_shared(Arc::clone(base), None);
        Draft { base: Arc::clone(base), scratch, commands: Vec::new() }
    }

    fn run(&mut self, command: &'static str, p: Value) -> Result<(), String> {
        self.scratch.execute(command, &p)?;
        self.commands.push((command, p));
        Ok(())
    }
}

/// The window's state between frames.
pub(crate) struct MaterialsDialog {
    /// What was changed here and waits for OK.
    draft: Option<Draft>,
    /// OK was pressed: what was still being typed is taken in first, then everything is done.
    finishing: bool,
    /// Opened from a family document (FE-19): it says the project's materials change, now.
    pub(crate) from_family: bool,
    picked: String,
    /// Its name as typed: a rename once typed in.
    name: String,
    search: String,
    /// Whether the list shows the favorites alone.
    starred_only: bool,
    /// The names the user keeps in their favorites, as starred here; and as the file had them.
    starred: BTreeSet<String>,
    kept: BTreeSet<String>,
    /// The colours as picked, by the command's key: applied once the mouse lets go.
    pending: BTreeMap<&'static str, [u8; 3]>,
    /// Its transparency as set on the slider, percent (applied once the mouse lets go).
    clear: Option<u8>,
    /// Its priority as set on the slider or in its field (applied once the mouse lets go).
    strong: Option<u16>,
    /// Whether the list is the strongest material first, each with its priority.
    by_priority: bool,
    /// What was selected as the window opened, whose materials the list marks.
    selection: Vec<Id>,
    /// The materials of `selection`, and the model they were read from.
    used: Option<(Arc<Model>, BTreeMap<String, Used>)>,
    /// Whether the list shows the selection's materials alone.
    used_only: bool,
    /// Whether the list has yet to be scrolled to the material picked.
    reveal: bool,
    /// The fields of its texture and of its image fills as typed (a tile's width and height, the angle, the offset across and
    /// up), by the command's key, for the material and texture they were made from.
    typed: BTreeMap<&'static str, (String, Texture, [String; 5])>,
    /// The image fills' tiles as drawn, by material and whether it's the cut's, and what each was drawn of.
    fills: HashMap<(String, bool), (String, TextureHandle)>,
    /// The tiles drawn for the list, by material, and what each was drawn of.
    tiles: HashMap<String, (String, TextureHandle)>,
    /// The cube as drawn, and what it was drawn of.
    cube: Option<(String, TextureHandle)>,
    /// How the cube is turned and tilted, radians.
    view: [f64; 2],
    /// The parameters' values as typed, for the material and the values they were made from.
    values: Option<TypedValues>,
    /// The physical properties (density, mass_per_m2, grade) as typed.
    physical: Option<TypedPhysical>,
    /// A new parameter being named: its name and what it holds.
    adding: Option<(String, ParameterKind)>,
    /// The Standard Colors window, while it is open.
    colors: Option<ColorPicker>,
    /// What the last change could not do.
    error: Option<String>,
}

/// The Standard Colors window: the collections, the one shown, what is searched for, the colour picked, a file being imported.
pub(crate) struct ColorPicker {
    collections: Vec<Collection>,
    shown: usize,
    search: String,
    code: Option<String>,
    /// A CSV file on its way in: the file, the collection's name and where its colours are from, as typed.
    importing: Option<(PathBuf, String, String)>,
    error: Option<String>,
}

impl ColorPicker {
    fn new(path: Option<&Path>) -> ColorPicker {
        let (kept, error) = match path.map(Kept::read).transpose() {
            Ok(kept) => (kept.unwrap_or_default(), None),
            Err(e) => (Kept::default(), Some(e)),
        };
        ColorPicker { collections: standard_colors::all(&kept), shown: 0, search: String::new(), code: None, importing: None, error }
    }
}

/// The names kept in the favorites file at `path`, or at the usual place.
fn starred(path: Option<&PathBuf>) -> BTreeSet<String> {
    let path = path.cloned().or_else(favorites::default_path);
    path.and_then(|p| Favorites::read(&p).ok()).map_or_else(BTreeSet::new, |f| f.materials.into_keys().collect())
}

impl MaterialsDialog {
    pub(crate) fn new(m: &Model, favorites: Option<&PathBuf>) -> MaterialsDialog {
        let picked = m.materials.keys().next().cloned().unwrap_or_default();
        let kept = starred(favorites);
        MaterialsDialog {
            draft: None,
            finishing: false,
            from_family: false,
            name: picked.clone(),
            picked,
            search: String::new(),
            starred_only: false,
            starred: kept.clone(),
            kept,
            pending: BTreeMap::new(),
            clear: None,
            strong: None,
            by_priority: false,
            selection: Vec::new(),
            used: None,
            used_only: false,
            reveal: false,
            typed: BTreeMap::new(),
            fills: HashMap::new(),
            tiles: HashMap::new(),
            cube: None,
            view: CUBE_VIEW,
            values: None,
            physical: None,
            adding: None,
            colors: None,
            error: None,
        }
    }

    /// The draft over the project as it is now: made afresh, with the changes made here so far, when the project changed meanwhile
    /// (someone in a Co-Work session, the Favorites window). A change that no longer goes is dropped, and said.
    fn draft(&mut self, project: &Arc<Model>) -> &mut Draft {
        let old = self.draft.take();
        let draft = match old {
            Some(d) if Arc::ptr_eq(&d.base, project) => d,
            old => {
                let mut fresh = Draft::new(project);
                for (command, p) in old.map(|d| d.commands).unwrap_or_default() {
                    if let Err(e) = fresh.run(command, p) {
                        self.error = Some(e);
                    }
                }
                fresh
            }
        };
        self.draft.insert(draft)
    }

    /// Runs `command` on the draft: whether it went, and what is wrong said in the window when it didn't.
    fn change(&mut self, project: &Arc<Model>, command: &'static str, p: Value) -> bool {
        self.error = self.draft(project).run(command, p).err();
        self.error.is_none()
    }

    /// Whether anything here waits for OK.
    fn changed(&self) -> bool {
        self.starred != self.kept || self.draft.as_ref().is_some_and(|d| !d.commands.is_empty())
    }

    /// The materials as the window shows them.
    #[cfg(test)]
    pub(crate) fn shown(&self) -> Option<&Arc<Model>> {
        self.draft.as_ref().map(|d| &d.scratch.model)
    }

    /// The window opened on what elements `ids` are made of: their materials marked, the first of them picked.
    pub(crate) fn on(mut self, m: &Arc<Model>, ids: &[Id]) -> MaterialsDialog {
        self.selection = ids.to_vec();
        self.look(m);
        if let Some(first) = self.used.as_ref().and_then(|(_, used)| used.keys().next().cloned()) {
            self.pick(first);
            self.reveal = true;
        }
        self
    }

    /// The selection's materials read again, where the model is another one than they were read from.
    fn look(&mut self, m: &Arc<Model>) {
        if !self.selection.is_empty() && !self.used.as_ref().is_some_and(|(of, _)| Arc::ptr_eq(of, m)) {
            self.used = Some((Arc::clone(m), bimcraft_core::material_use::of(m, &self.selection)));
        }
    }

    /// How the selection is made of material `name`; none where it isn't.
    fn use_of(&self, name: &str) -> Option<&Used> {
        self.used.as_ref()?.1.get(name)
    }

    /// Material `name` picked, what was being typed for the last one let go.
    fn pick(&mut self, name: String) {
        self.name.clone_from(&name);
        self.picked = name;
        self.pending.clear();
        self.clear = None;
        self.strong = None;
        self.values = None;
        self.physical = None;
        self.adding = None;
        self.error = None;
    }
}

/// What a frame of the window asks for, done once it is drawn.
#[derive(Default)]
struct Asked {
    run: Option<Value>,
    /// Whether the project's elements cut each other by priority, turned on or off.
    priorities: Option<bool>,
    picked: Option<String>,
    /// A material to star (true) or to unstar.
    star: Option<(String, bool)>,
    /// A picture for the material's texture.
    picture: bool,
    /// A picture for an image fill: the cut's (true) or the surfaces'.
    fill_picture: Option<bool>,
    favorites: bool,
    /// The Asset Manager, on the materials.
    assets: bool,
    colors: bool,
    parameter: Option<Value>,
    wrong: Option<String>,
}

fn rgb([r, g, b]: [u8; 3]) -> Color32 {
    Color32::from_rgb(r, g, b)
}

/// A five-pointed star round `c`, filled or drawn round.
fn paint_star(p: &Painter, c: Pos2, r: f32, filled: bool, colour: Color32) {
    let points: Vec<Pos2> = (0..10)
        .map(|k| {
            let a = -std::f32::consts::FRAC_PI_2 + k as f32 * std::f32::consts::PI / 5.0;
            let radius = if k % 2 == 0 { r } else { r * 0.45 };
            c + vec2(a.cos(), a.sin()) * radius
        })
        .collect();
    if filled {
        // A fan from its middle: a star is no convex shape.
        let mut mesh = Mesh::default();
        mesh.colored_vertex(c, colour);
        points.iter().for_each(|q| mesh.colored_vertex(*q, colour));
        for k in 0..10u32 {
            mesh.add_triangle(0, k + 1, (k + 1) % 10 + 1);
        }
        p.add(Shape::mesh(mesh));
    } else {
        p.add(Shape::closed_line(points, Stroke::new(1.0, colour)));
    }
}

/// A pattern over `rect`: one of the project's fill patterns by its name, else one drawn in code.
pub(crate) fn paint_choice(ui: &Ui, rect: Rect, model: &Model, (pattern, fill): (Pattern, Option<&String>), colour: Color32) {
    if let Some(p) = fill.and_then(|n| model.fill_patterns.get(n)) {
        crate::fillpatterns::paint_pattern(ui, rect, Some(p), colour);
        return;
    }
    let swatch = pattern_swatch(pattern, f64::from(rect.width()), f64::from(rect.height()));
    let painter = ui.painter_at(rect);
    if swatch.solid {
        painter.rect_filled(rect, 0.0, colour);
    }
    for [a, b] in swatch.lines {
        let at = |q: bimcraft_core::geom::P2| rect.min + vec2(q.0 as f32, q.1 as f32);
        painter.line_segment([at(a), at(b)], Stroke::new(1.0, colour));
    }
}

/// A pattern on paper, `size` across, with a border.
fn pattern_tile(ui: &mut Ui, size: egui::Vec2, model: &Model, layers: &[((Pattern, Option<&String>), Color32)]) -> Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect_filled(rect, 2.0, Color32::WHITE);
    for (choice, colour) in layers {
        paint_choice(ui, rect.shrink(1.0), model, (choice.0, choice.1), *colour);
    }
    ui.painter().rect_stroke(rect, 2.0, Stroke::new(1.0, pal().border), StrokeKind::Inside);
    response
}

/// A row of a drop-down of patterns: a swatch of it, and its name.
/// `note` follows the name, faint: where it doesn't show.
fn pattern_row(
    ui: &mut Ui,
    model: &Model,
    choice: (Pattern, Option<&String>),
    (name, note): (&str, Option<&str>),
    selected: bool,
    colour: Color32,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width().max(210.0), ROW), Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, name));
    if selected || response.hovered() {
        ui.painter().rect_filled(rect, 2.0, if selected { pal().select_fill } else { pal().hover_fill });
    }
    let tile = Rect::from_min_size(rect.min + vec2(4.0, 4.0), vec2(52.0, ROW - 8.0));
    ui.painter().rect_filled(tile, 1.0, Color32::WHITE);
    paint_choice(ui, tile.shrink(1.0), model, choice, colour);
    ui.painter().rect_stroke(tile, 1.0, Stroke::new(1.0, pal().border), StrokeKind::Inside);
    let font = egui::TextStyle::Body.resolve(ui.style());
    let at = ui.painter().text(pos2(tile.right() + 8.0, rect.center().y), egui::Align2::LEFT_CENTER, name, font, pal().text);
    if let Some(note) = note {
        let font = egui::TextStyle::Small.resolve(ui.style());
        ui.painter().text(pos2(at.right() + 8.0, rect.center().y), egui::Align2::LEFT_CENTER, note, font, pal().muted);
    }
    response
}

/// Says under a surface's pattern or picture, in line with the fields, that plans alone show it: a warning triangle, drawn as the
/// interface's font has none, and the words.
fn plans_only(ui: &mut Ui, text: &str) {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.add_space(LABEL + 10.0);
        let (sign, _) = ui.allocate_exact_size(vec2(15.0, 14.0), Sense::hover());
        let (p, colour) = (ui.painter(), pal().error);
        let corners = vec![sign.center_top() + vec2(0.0, 0.5), sign.right_bottom() - vec2(0.5, 1.0), sign.left_bottom() + vec2(0.5, -1.0)];
        p.add(Shape::closed_line(corners, Stroke::new(1.3, colour)));
        let x = sign.center().x;
        p.line_segment([pos2(x, sign.top() + 4.5), pos2(x, sign.top() + 8.5)], Stroke::new(1.3, colour));
        p.circle_filled(pos2(x, sign.top() + 10.7), 0.8, colour);
        ui.add(egui::Label::new(RichText::new(text).small().color(pal().text)).wrap());
    });
}

/// A row's label, at the left of a column `width` across.
fn row_label(ui: &mut Ui, text: &str, width: f32) -> Response {
    ui.allocate_ui_with_layout(vec2(width, 20.0), Layout::left_to_right(Align::Center), |ui| {
        ui.set_min_width(width);
        ui.label(text)
    })
    .inner
}

/// The title of a column: its name, as the Studio dialog sets it, with nothing under it.
fn title(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).font(crate::style::semibold(14.0)));
    ui.add_space(10.0);
}

/// A group's heading: a hairline across the column, then its name.
fn heading(ui: &mut Ui, text: &str) {
    ui.add_space(10.0);
    let line = ui.available_rect_before_wrap();
    ui.painter().hline(line.x_range(), line.top(), Stroke::new(1.0, crate::popup::soft_line()));
    ui.add_space(8.0);
    ui.label(RichText::new(text).font(crate::style::semibold(13.0)));
    ui.add_space(8.0);
}

/// One of a material's four patterns: which it is, what its commands call it, what it shows.
struct Row {
    label: &'static str,
    name: &'static str,
    color_name: &'static str,
    key: &'static str,
    color_key: &'static str,
    pattern: Pattern,
    fill: Option<String>,
    color: Option<[u8; 3]>,
}

fn rows(m: &Material, cut: bool) -> [Row; 2] {
    let back = |l: &Option<PatternLayer>| l.clone().unwrap_or_default();
    let (fg, fill, color, bg) = if cut {
        (m.cut, m.cut_pattern.clone(), m.cut_color, back(&m.cut_background))
    } else {
        (m.surface, m.surface_pattern.clone(), m.surface_color, back(&m.surface_background))
    };
    let names = if cut {
        (
            msg!("Cut Foreground Pattern"),
            msg!("Cut Foreground Color"),
            msg!("Cut Background Pattern"),
            msg!("Cut Background Color"),
            ("cut", "cut_color", "cut_background", "cut_background_color"),
        )
    } else {
        (
            msg!("Surface Foreground Pattern"),
            msg!("Surface Foreground Color"),
            msg!("Surface Background Pattern"),
            msg!("Surface Background Color"),
            ("surface", "surface_color", "surface_background", "surface_background_color"),
        )
    };
    [
        Row {
            label: msg!("Foreground"),
            name: names.0,
            color_name: names.1,
            key: names.4.0,
            color_key: names.4.1,
            pattern: fg,
            fill,
            color,
        },
        Row {
            label: msg!("Background"),
            name: names.2,
            color_name: names.3,
            key: names.4.2,
            color_key: names.4.3,
            pattern: bg.pattern,
            fill: bg.fill,
            color: bg.color,
        },
    ]
}

/// A colour's button: what is picked is applied once the mouse lets go.
fn colour_button(ui: &mut Ui, d: &mut MaterialsDialog, asked: &mut Asked, (key, name): (&'static str, &str), now: [u8; 3], released: bool) {
    let picked = d.picked.clone();
    let colour = d.pending.entry(key).or_insert(now);
    // As tall as the fields beside it, and the same across wherever it stands.
    let r = ui
        .scope(|ui| {
            ui.spacing_mut().interact_size = vec2(40.0, 28.0);
            crate::colour::srgb(ui, colour)
        })
        .inner;
    r.widget_info(|| WidgetInfo::labeled(Role::ColorWell, true, name));
    if released && *colour != now {
        asked.run = Some(json!({"name": picked, key: *colour}));
    }
}

/// A colour as the Studio dialog sets it: a box with its swatch, which opens the picker, and its code.
fn colour_field(ui: &mut Ui, d: &mut MaterialsDialog, asked: &mut Asked, (key, name): (&'static str, &str), now: [u8; 3], released: bool) {
    let picked = d.picked.clone();
    let colour = d.pending.entry(key).or_insert(now);
    egui::Frame::new()
        .fill(pal().surface)
        .stroke(Stroke::new(1.0, pal().border))
        .corner_radius(4)
        .inner_margin(egui::Margin::symmetric(9, 0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_height(26.0);
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().interact_size = vec2(18.0, 18.0);
                let r = ui.color_edit_button_srgb(colour);
                r.widget_info(|| WidgetInfo::labeled(Role::ColorWell, true, name));
                ui.label(format!("#{:02X}{:02X}{:02X}", colour[0], colour[1], colour[2]));
            });
        });
    if released && *colour != now {
        asked.run = Some(json!({"name": picked, key: *colour}));
    }
}

/// The left column: what can be done to the library, and its materials.
fn library(ui: &mut Ui, area: Rect, d: &mut MaterialsDialog, model: &Model, asked: &mut Asked) {
    let clip = ui.ctx().content_rect();
    let split = area.bottom() - ACTIONS;
    let mut top = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(area.min, pos2(area.right(), split))));
    top.set_clip_rect(clip);
    top.spacing_mut().item_spacing.y = 0.0;
    top.add_space(17.0);
    egui::Frame::new().inner_margin(egui::Margin { left: 17, right: 0, top: 0, bottom: 0 }).show(&mut top, |ui| {
        ui.label(RichText::new(t("Material library")).font(crate::style::semibold(14.0)));
    });
    tabs(&mut top, d);
    top.add_space(12.0);
    egui::Frame::new().inner_margin(egui::Margin { left: 14, right: 14, top: 0, bottom: 0 }).show(&mut top, |ui| {
        let hint = t("Search materials");
        let r = ui.add_sized(
            [ui.available_width(), 33.0],
            TextEdit::singleline(&mut d.search).hint_text(hint).align(egui::Align2::LEFT_CENTER).margin(egui::Margin {
                left: 28,
                right: 8,
                top: 0,
                bottom: 0,
            }),
        );
        let at = Rect::from_center_size(pos2(r.rect.left() + 15.0, r.rect.center().y), vec2(14.0, 14.0));
        crate::icons::paint(ui.painter(), crate::icons::Icon::Search, at, pal().muted);
    });
    top.add_space(7.0);
    selection_bar(&mut top, d);
    let query = d.search.trim().to_lowercase();
    let mut names: Vec<&String> = model
        .materials
        .keys()
        .filter(|n| query.is_empty() || n.to_lowercase().contains(&query))
        .filter(|n| !d.starred_only || d.starred.contains(*n))
        .filter(|n| !d.used_only || d.use_of(n).is_some())
        .collect();
    if d.by_priority {
        // As `priority::ranked` lists them: the strongest first, then by name, which they come in.
        names.sort_by_key(|n| std::cmp::Reverse(priority::of(model, n)));
    }
    top.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let mut list = ScrollArea::vertical().id_salt("material-list").auto_shrink([false, false]);
        if std::mem::take(&mut d.reveal)
            && let Some(k) = names.iter().position(|n| **n == d.picked)
        {
            // With a row over it, so it's seen to be inside the list.
            list = list.vertical_scroll_offset(k.saturating_sub(1) as f32 * ROW);
        }
        list.show_rows(ui, ROW, names.len(), |ui, range| {
            for name in names.get(range).unwrap_or_default() {
                let Some(m) = model.materials.get(*name) else { continue };
                material_row(ui, d, model, m, name, asked);
            }
        });
    });
    ui.painter().clone().with_clip_rect(clip).hline(area.x_range(), split, Stroke::new(1.0, crate::popup::soft_line()));
    let bar = Rect::from_min_max(pos2(area.left() + 14.0, split), pos2(area.right() - 14.0, area.bottom()));
    let mut bottom = ui.new_child(egui::UiBuilder::new().max_rect(bar).layout(Layout::left_to_right(Align::Center)));
    bottom.set_clip_rect(clip);
    actions(&mut bottom, d, model, asked);
}

/// The height of the bar of New, Duplicate and Delete under the list.
const ACTIONS: f32 = 51.0;

/// The tabs over the list: the project's materials, and the ones the user starred; a hairline under them, and an accent
/// one under the open tab.
fn tabs(ui: &mut Ui, d: &mut MaterialsDialog) {
    let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::hover());
    let mut x = bar.left() + 17.0;
    for (favorites, label, access) in
        [(false, msg!("Project"), msg!("Project materials")), (true, msg!("Favorites"), msg!("Favorites only"))]
    {
        let on = d.starred_only == favorites;
        let font = if on { crate::style::semibold(13.0) } else { egui::FontId::proportional(13.0) };
        let ink = if on { pal().accent_ink } else { pal().muted };
        let galley = ui.painter().layout_no_wrap(t(label).to_string(), font, ink);
        let tab = Rect::from_min_size(pos2(x, bar.top()), vec2(galley.size().x + 4.0, bar.height()));
        let r = ui.interact(tab, ui.scope_id().with(("material-tab", favorites)), Sense::click());
        let access = t(access);
        r.widget_info(|| WidgetInfo::selected(if favorites { Role::CheckBox } else { Role::Button }, true, on, access));
        if r.clicked() {
            d.starred_only = favorites;
        }
        ui.painter().galley(pos2(tab.left() + 2.0, tab.center().y - galley.size().y / 2.0), galley, ink);
        if on {
            ui.painter().rect_filled(Rect::from_min_max(pos2(tab.left(), tab.bottom() - 2.0), tab.max), 0.0, pal().accent);
        }
        x = tab.right() + 17.0;
    }
    // At the right, small: the strongest first, in place of by name.
    let ink = if d.by_priority { pal().accent_ink } else { pal().muted };
    let galley = ui.painter().layout_no_wrap(t("Priority").to_string(), egui::FontId::proportional(11.0), ink);
    let left = (bar.right() - 14.0 - galley.size().x - 10.0).max(x - 8.0);
    let sort = Rect::from_min_size(pos2(left, bar.top() + 8.0), vec2(galley.size().x + 10.0, bar.height() - 16.0));
    let r = ui.interact(sort, ui.scope_id().with("material-by-priority"), Sense::click());
    r.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, d.by_priority, t("Sort by priority")));
    if r.clicked() {
        d.by_priority = !d.by_priority;
    }
    if d.by_priority || r.hovered() {
        ui.painter().rect_filled(sort, 3.0, if d.by_priority { pal().select_fill } else { pal().hover_fill });
    }
    ui.painter().galley(pos2(sort.left() + 5.0, sort.center().y - galley.size().y / 2.0), galley, ink);
    r.on_hover_text(t("List the strongest material first"));
    ui.painter().hline(bar.x_range(), bar.bottom() - 0.5, Stroke::new(1.0, crate::popup::soft_line()));
}

/// Over the list when something is selected: how many materials it is made of, which a click shows alone.
fn selection_bar(ui: &mut Ui, d: &mut MaterialsDialog) {
    let Some(n) = d.used.as_ref().map(|(_, used)| used.len()) else { return };
    let (bar, r) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
    r.widget_info(|| WidgetInfo::selected(Role::CheckBox, n > 0, d.used_only, t("Only the selection's materials")));
    if r.clicked() && (n > 0 || d.used_only) {
        d.used_only = !d.used_only;
        d.reveal = true;
    }
    if d.used_only || (r.hovered() && n > 0) {
        ui.painter().rect_filled(bar, 0.0, if d.used_only { pal().select_fill } else { pal().hover_fill });
    }
    let ink = if d.used_only { pal().accent_ink } else { pal().muted };
    if n > 0 {
        ui.painter().circle_filled(pos2(bar.left() + 22.5, bar.center().y), DOT, pal().accent);
    }
    let text = if n > 0 { tf("Of the selection: {}", &[&n.to_string()]) } else { t("The selection has no material").to_string() };
    let at = pos2(bar.left() + if n > 0 { 39.0 } else { 17.0 }, bar.center().y);
    ui.painter_at(bar.shrink2(vec2(6.0, 0.0))).text(at, egui::Align2::LEFT_CENTER, text, egui::FontId::proportional(12.0), ink);
    r.on_hover_text(t("List only what the selected elements are made of"));
}

/// The radius of the dot that marks a material of the selection.
const DOT: f32 = 3.0;

/// What a material's row says when it is pointed at: its name and, of the selection's, what it is there.
fn row_tip(d: &MaterialsDialog, name: &str) -> String {
    let Some(used) = d.use_of(name) else { return name.to_string() };
    let of = tf("In {} of {} selected", &[&used.elements.len().to_string(), &d.selection.len().to_string()]);
    let mut lines = vec![name.to_string(), of];
    let more = used.layers.len().saturating_sub(TIP_LAYERS);
    lines.extend(used.layers.iter().take(TIP_LAYERS).map(|(of, k)| tf("{}: layer {}", &[of, &k.to_string()])));
    if more > 0 {
        lines.push(tf("and {} more", &[&more.to_string()]));
    }
    lines.join("\n")
}

/// The most layers a row's tip lists.
const TIP_LAYERS: usize = 6;

/// New (a custom material or a standard colour), Duplicate and Delete.
fn actions(ui: &mut Ui, d: &mut MaterialsDialog, model: &Model, asked: &mut Asked) {
    // Three buttons in the 190 the bar has: tighter than the dialog's others, so the last ends inside the column.
    ui.spacing_mut().item_spacing.x = 5.0;
    ui.spacing_mut().button_padding.x = 6.0;
    ui.spacing_mut().interact_size.y = 30.0;
    ui.menu_button(t("New"), |ui| {
        if ui.button(t("Custom")).clicked() {
            let fresh = (1..).map(|n| format!("{} {n}", t("Material"))).find(|n| !model.materials.contains_key(n)).unwrap_or_default();
            asked.run = Some(json!({"name": fresh}));
            asked.picked = Some(fresh);
            ui.close();
        }
        if ui.button(t("Standard Color…")).clicked() {
            asked.colors = true;
            ui.close();
        }
    });
    let there = model.materials.contains_key(&d.picked);
    if ui.add_enabled(there, Button::new(t("Duplicate"))).clicked() {
        let copy = (2..).map(|n| format!("{} {n}", d.picked)).find(|n| !model.materials.contains_key(n)).unwrap_or_default();
        asked.run = Some(json!({"name": d.picked, "duplicate": copy}));
        asked.picked = Some(copy);
    }
    if ui.add_enabled(there, Button::new(t("Delete"))).clicked() {
        asked.run = Some(json!({"name": d.picked, "delete": true}));
        asked.picked = model.materials.keys().find(|n| **n != d.picked).cloned();
    }
}

/// A material of the list: its swatch and name, the open one on a tint with an accent bar at its left, and its star at the right.
fn material_row(ui: &mut Ui, d: &mut MaterialsDialog, model: &Model, m: &Material, name: &String, asked: &mut Asked) {
    let selected = *name == d.picked;
    let used = d.use_of(name).is_some();
    let (rect, row) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
    row.widget_info(|| {
        let mut info = WidgetInfo::selected(Role::Button, true, selected, name.as_str());
        info.current_text_value = used.then(|| t("Of the selection").to_string());
        info
    });
    if used && !selected {
        ui.painter().rect_filled(rect, 0.0, pal().select_fill.gamma_multiply(0.5));
    }
    if selected || row.hovered() {
        ui.painter().rect_filled(rect, 0.0, if selected { pal().select_fill } else { pal().hover_fill });
    }
    if selected {
        ui.painter().rect_filled(Rect::from_min_size(rect.min, vec2(2.0, rect.height())), 0.0, pal().accent);
    }
    if row.clicked() {
        asked.picked = Some(name.clone());
    }
    if used {
        ui.painter().circle_filled(pos2(rect.left() + 8.5, rect.center().y), DOT, pal().accent);
    }
    // A tile of what it looks like.
    let tile = Rect::from_center_size(pos2(rect.left() + 22.5, rect.center().y), vec2(15.0, 15.0));
    if ui.is_rect_visible(tile) {
        let key = format!("{:?}", (m.color, &m.texture));
        if m.texture.is_some() && d.tiles.get(name).is_none_or(|(k, _)| *k != key) {
            let id = format!("material-tile-{name}");
            match crate::favorites::swatch(ui.ctx(), &id, m, &model.images, 32) {
                Some(h) => drop(d.tiles.insert(name.clone(), (key, h))),
                None => drop(d.tiles.remove(name)),
            }
        }
        match d.tiles.get(name).filter(|_| m.texture.is_some()) {
            Some((_, h)) => {
                ui.painter().image(h.id(), tile, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
            None => {
                ui.painter().rect_filled(tile, 3.0, rgb(m.color));
            }
        }
        ui.painter().rect_stroke(tile, 3.0, Stroke::new(1.0, pal().border), StrokeKind::Inside);
    }
    // Its star, which a click turns on and off.
    let kept = d.starred.contains(name);
    let spot = Rect::from_center_size(pos2(rect.right() - 20.0, rect.center().y), vec2(20.0, 20.0));
    let star = ui.interact(spot, ui.scope_id().with(("material-star", name)), Sense::click());
    let label = tf("Favorite {}", &[name.as_str()]);
    star.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, kept, &label));
    if star.clicked() {
        asked.star = Some((name.clone(), !kept));
    }
    let colour = if kept {
        pal().accent_ink
    } else if star.hovered() {
        pal().text
    } else {
        pal().muted
    };
    paint_star(ui.painter(), spot.center(), 7.0, kept, colour);
    let ink = if selected { pal().accent_ink } else { pal().text };
    let font = if selected { crate::style::semibold(13.0) } else { egui::TextStyle::Body.resolve(ui.style()) };
    // How strong it is, before the star, where the list is in that order: faint where it says nothing itself.
    let mut end = spot.left() - 4.0;
    if d.by_priority {
        let number = priority::of(model, name).to_string();
        let shade = if m.priority.is_some() { ink } else { pal().muted };
        let at = pos2(end - 2.0, rect.center().y);
        let drawn = ui.painter().text(at, egui::Align2::RIGHT_CENTER, number, egui::FontId::proportional(11.0), shade);
        end = drawn.left() - 6.0;
    }
    let text = Rect::from_min_max(pos2(tile.right() + 9.0, rect.top()), pos2(end, rect.bottom()));
    ui.painter_at(text).text(pos2(text.left(), rect.center().y), egui::Align2::LEFT_CENTER, name.as_str(), font, ink);
    if row.hovered() {
        row.on_hover_text(row_tip(d, name));
    }
}

/// A slider from 0 to `most`, as the Studio dialog sets it, leaving `room` at its right for what it says.
fn rail<N: egui::emath::Numeric>(ui: &mut Ui, value: &mut N, most: N, room: f32, label: egui::Id) -> Response {
    // The slider is only asked: its rail and handle are drawn below, the handle faint until it is dragged.
    let v = ui.visuals_mut();
    v.slider_trailing_fill = false;
    v.handle_shape = egui::style::HandleShape::Circle;
    for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active] {
        w.bg_fill = Color32::TRANSPARENT;
        w.weak_bg_fill = Color32::TRANSPARENT;
        w.fg_stroke = Stroke::NONE;
        w.expansion = 0.0;
    }
    ui.spacing_mut().slider_width = (ui.available_width() - room).max(60.0);
    let zero = N::from_f64(0.0);
    let r = ui.add(Slider::new(value, zero..=most).show_value(false)).labelled_by(label);
    // The slider's own handle is invisible but as wide as this one is drawn, a little smaller than it would be.
    let radius = 8.0;
    let reach = r.rect.height() / 2.5;
    let rail = Rect::from_center_size(r.rect.center(), vec2(r.rect.width(), 4.0));
    let part = (value.to_f64() / most.to_f64().max(1.0)) as f32;
    let x = egui::lerp(r.rect.left() + reach..=r.rect.right() - reach, part.clamp(0.0, 1.0));
    let p = ui.painter();
    p.rect_filled(rail, 2.0, pal().border);
    p.rect_filled(Rect::from_min_max(rail.min, pos2(x, rail.max.y)), 2.0, pal().accent);
    // Solid, and the accent softened into the page until it is dragged.
    let handle = if r.dragged() { pal().accent } else { pal().accent.lerp_to_gamma(pal().surface, 0.4) };
    p.circle_filled(pos2(x, rail.center().y), radius, handle);
    r
}

/// How strong the material is where elements overlap.
fn intersections(ui: &mut Ui, d: &mut MaterialsDialog, model: &Model, m: &Material, asked: &mut Asked, released: bool) {
    heading(ui, t("Intersections"));
    Grid::new("material-priority").num_columns(2).spacing(vec2(10.0, 7.0)).min_col_width(LABEL).show(ui, |ui| {
        let l = ui.label(t("Intersection Priority"));
        let now = priority::of(model, &d.picked);
        let strong = d.strong.get_or_insert(now);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            // (The rail's colours are its own: the field beside it keeps the dialog's.)
            ui.scope(|ui| rail(ui, strong, priority::MAX, 62.0, l.id));
            let field = egui::DragValue::new(strong).range(0..=priority::MAX).update_while_editing(false);
            ui.add_sized([52.0, 28.0], field).labelled_by(l.id);
        });
        let typing = ui.memory(|x| x.focused().is_some());
        if released && *strong != now {
            asked.run = Some(json!({"name": d.picked, "priority": *strong}));
        } else if released && !typing {
            *strong = now;
        }
        ui.end_row();
        ui.label("");
        let says = if m.priority.is_some() {
            t("The stronger material keeps the volume where elements overlap.")
        } else {
            t("Not set: it counts as 500.")
        };
        ui.label(RichText::new(says).small().color(pal().muted));
        ui.end_row();
    });
}

/// The middle column: how the material looks.
fn settings(ui: &mut Ui, d: &mut MaterialsDialog, model: &Model, m: &Material, asked: &mut Asked, released: bool) {
    ui.spacing_mut().interact_size.y = 28.0;
    title(ui, t("Material properties"));
    Grid::new("material").num_columns(2).spacing(vec2(10.0, 7.0)).min_col_width(LABEL).show(ui, |ui| {
        let l = ui.label(t("Name"));
        let r = ui.add(TextEdit::singleline(&mut d.name).desired_width(f32::INFINITY)).labelled_by(l.id);
        if r.lost_focus() && !d.name.trim().is_empty() && d.name.trim() != d.picked {
            asked.run = Some(json!({"name": d.picked, "rename": d.name.trim()}));
            asked.picked = Some(d.name.trim().to_string());
        }
        ui.end_row();
    });
    heading(ui, t("Graphics"));
    Grid::new("material-shading").num_columns(2).spacing(vec2(10.0, 7.0)).min_col_width(LABEL).show(ui, |ui| {
        ui.label(t("Color"));
        colour_field(ui, d, asked, ("color", t("Color")), m.color, released);
        ui.end_row();
        // How see-through the 3D view draws what is made of it, percent.
        let l = ui.label(t("Transparency"));
        let clear = d.clear.get_or_insert(m.transparency);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            rail(ui, clear, 100, 50.0, l.id);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(format!("{}%", *clear)));
        });
        if released && *clear != m.transparency {
            asked.run = Some(json!({"name": d.picked, "transparency": *clear}));
        }
        ui.end_row();
    });
    intersections(ui, d, model, m, asked, released);
    for (cut, label) in [(false, msg!("Surface Pattern")), (true, msg!("Cut Pattern"))] {
        heading(ui, t(label));
        let image = if cut { &m.cut_image } else { &m.surface_image };
        fill_switch(ui, d, asked, cut, image.is_some());
        if let Some(x) = image {
            image_fill(ui, d, model, m, x, cut, asked);
            if !cut {
                plans_only(ui, t("An image fill shows in plans only: sections and elevations leave it out."));
            }
            continue;
        }
        // Label, swatch, the pattern's name (the room that is left) and its colour: the colour ends where the fields above do.
        let name_w = (ui.available_width() - LABEL - 52.0 - 40.0 - 30.0).max(120.0);
        Grid::new(("material-patterns", cut)).num_columns(4).spacing(vec2(10.0, 7.0)).min_col_width(0.0).show(ui, |ui| {
            for row in rows(m, cut) {
                row_label(ui, t(row.label), LABEL);
                let ink = row.color.map_or(Color32::BLACK, rgb);
                pattern_tile(ui, vec2(52.0, 28.0), model, &[((row.pattern, row.fill.as_ref()), ink)]);
                let shown = row.fill.clone().unwrap_or_else(|| t(pattern_name(row.pattern)).to_string());
                let c = ComboBox::from_id_salt(("material-pattern", row.key)).selected_text(shown).width(name_w).height(320.0).show_ui(
                    ui,
                    |ui| {
                        ui.set_min_width(230.0);
                        // A surface's pattern that isn't lines draws nothing in an elevation: its row says so.
                        let note = |p: Pattern, fill: Option<&String>| {
                            let shows = cut || pattern_shows_in_section(model, p, fill.map(String::as_str));
                            (!shows).then(|| t("In plans only"))
                        };
                        for (p, name) in PATTERNS {
                            let on = row.fill.is_none() && p == row.pattern;
                            if pattern_row(ui, model, (p, None), (t(name), note(p, None)), on, ink).clicked() {
                                asked.run = Some(json!({"name": d.picked, row.key: p}));
                            }
                        }
                        ui.separator();
                        for n in model.fill_patterns.keys() {
                            let on = row.fill.as_ref() == Some(n);
                            if pattern_row(ui, model, (Pattern::None, Some(n)), (n, note(Pattern::None, Some(n))), on, ink).clicked() {
                                asked.run = Some(json!({"name": d.picked, row.key: n}));
                            }
                        }
                    },
                );
                c.response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, t(row.name)));
                colour_button(ui, d, asked, (row.color_key, t(row.color_name)), row.color.unwrap_or([0, 0, 0]), released);
                ui.end_row();
            }
        });
        // One line for both: which of the two it is, its row in the list says.
        let hidden = |row: &Row| !pattern_shows_in_section(model, row.pattern, row.fill.as_deref());
        if let Some(row) = rows(m, cut).iter().find(|row| !cut && hidden(row)) {
            let name = row.fill.clone().unwrap_or_else(|| t(pattern_name(row.pattern)).to_string());
            plans_only(ui, &tf("{} shows in plans only: sections and elevations leave it out.", &[&name]));
        }
    }
    heading(ui, t("Texture"));
    texture(ui, d, model, m, asked);
}

/// Its texture: a pattern drawn in code or a picture, over its colour in the 3D view; a tile of it this big, turned and moved.
fn texture(ui: &mut Ui, d: &mut MaterialsDialog, model: &Model, m: &Material, asked: &mut Asked) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        let l = row_label(ui, t("Texture"), LABEL);
        // The picture's button is as wide as its words need and ends where the fields do; the drop-down has the rest.
        let load = 112.0;
        let now = m.texture.as_ref().map(|x| x.kind);
        let shown = now.map_or(t("None"), |k| t(texture_name(k)));
        let width = (ui.available_width() - load - 10.0).max(100.0);
        let c = ComboBox::from_id_salt("material-texture").selected_text(shown).width(width).show_ui(ui, |ui| {
            if ui.selectable_label(now.is_none(), t("None")).clicked() {
                asked.run = Some(json!({"name": d.picked, "texture": null}));
            }
            for k in TextureKind::ALL.into_iter().filter(|k| *k != TextureKind::Image) {
                if ui.selectable_label(now == Some(k), t(texture_name(k))).clicked() {
                    asked.run = Some(json!({"name": d.picked, "texture": {"kind": k}}));
                }
            }
        });
        c.response.labelled_by(l.id);
        if ui
            .add_sized([load, 28.0], egui::Button::new(t("Load Image…")))
            .on_hover_text(t("A JPG or PNG picture, taken into the project"))
            .clicked()
        {
            asked.picture = true;
        }
    });
    let Some(x) = &m.texture else { return };
    if let Some(p) = model.images.get(&x.image).filter(|_| x.kind == TextureKind::Image) {
        let (w, h) = p.size();
        ui.label(RichText::new(format!("{} ({w} × {h} px)", p.name())).color(pal().muted));
    }
    let labels = [msg!("Tile Width"), msg!("Tile Height"), msg!("Texture Angle"), msg!("Texture Offset Across"), msg!("Texture Offset Up")];
    tile_fields(ui, d, model, x, "texture", labels, asked);
}

/// Whether a material's surfaces (or its cut) show patterns or a picture: the picture, once a file is picked for it.
fn fill_switch(ui: &mut Ui, d: &MaterialsDialog, asked: &mut Asked, cut: bool, image: bool) {
    let (key, names) = if cut {
        ("cut_image", [msg!("Cut Pattern Fill"), msg!("Cut Image Fill")])
    } else {
        ("surface_image", [msg!("Surface Pattern Fill"), msg!("Surface Image Fill")])
    };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        row_label(ui, t("Fill"), LABEL);
        for (on, text, label, hover) in [
            (!image, msg!("Pattern"), names[0], msg!("A foreground and a background pattern")),
            (image, msg!("Image"), names[1], msg!("A JPG or PNG picture in place of the patterns")),
        ] {
            let r = ui.selectable_label(on, t(text));
            r.widget_info(|| WidgetInfo::selected(Role::Button, true, on, t(label)));
            if r.on_hover_text(t(hover)).clicked() && !on {
                if image {
                    asked.run = Some(json!({"name": d.picked, key: null}));
                } else {
                    asked.fill_picture = Some(cut);
                }
            }
        }
    });
}

/// An image fill's tile, drawn once for what it is of.
fn fill_tile(ctx: &Context, d: &mut MaterialsDialog, model: &Model, m: &Material, x: &Texture, cut: bool) -> Option<egui::TextureId> {
    let (id, key) = ((d.picked.clone(), cut), format!("{x:?}"));
    if d.fills.get(&id).is_none_or(|(k, _)| *k != key) {
        let side = 64;
        let rgb = Sampler::new(x, m.color, &model.images)?.swatch(side);
        let image = ColorImage::from_rgb([side, side], &rgb);
        d.fills.insert(id.clone(), (key, ctx.load_texture("material-image-fill", image, TextureOptions::LINEAR_REPEAT)));
    }
    d.fills.get(&id).map(|(_, h)| h.id())
}

/// A picture `rect` big, or the border of one.
fn paint_tile(ui: &Ui, rect: Rect, tile: Option<egui::TextureId>) {
    if let Some(id) = tile {
        // Repeated at its own proportions, however wide the box.
        let across = (rect.width() / rect.height().max(1.0)).max(1.0);
        let up = (rect.height() / rect.width().max(1.0)).max(1.0);
        ui.painter().image(id, rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(across, up)), Color32::WHITE);
    }
    ui.painter().rect_stroke(rect, 2.0, Stroke::new(1.0, pal().border), StrokeKind::Inside);
}

/// An image fill: its picture, another to load in its place, and how big a tile of it is, how turned and moved.
fn image_fill(ui: &mut Ui, d: &mut MaterialsDialog, model: &Model, m: &Material, x: &Texture, cut: bool, asked: &mut Asked) {
    let tile = fill_tile(ui.ctx(), d, model, m, x, cut);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        row_label(ui, t("Image"), 86.0);
        let (rect, _) = ui.allocate_exact_size(vec2(44.0, 44.0), Sense::hover());
        paint_tile(ui, rect, tile);
        ui.vertical(|ui| {
            if let Some(p) = model.images.get(&x.image) {
                let (w, h) = p.size();
                ui.label(RichText::new(format!("{} ({w} × {h} px)", p.name())).color(pal().muted));
            }
            let label = if cut { msg!("Replace Cut Image") } else { msg!("Replace Surface Image") };
            let r = ui.button(t("Replace Image…"));
            r.widget_info(|| WidgetInfo::labeled(Role::Button, true, t(label)));
            let limits = tf(
                "A JPG or PNG of up to {} MB, kept at up to {} px a side",
                &[&(FILL_MAX_BYTES >> 20).to_string(), &FILL_MAX_SIDE.to_string()],
            );
            if r.on_hover_text(limits).clicked() {
                asked.fill_picture = Some(cut);
            }
        });
    });
    let (key, labels) = if cut {
        (
            "cut_image",
            [
                msg!("Cut Image Width"),
                msg!("Cut Image Height"),
                msg!("Cut Image Angle"),
                msg!("Cut Image Offset Across"),
                msg!("Cut Image Offset Up"),
            ],
        )
    } else {
        (
            "surface_image",
            [
                msg!("Surface Image Width"),
                msg!("Surface Image Height"),
                msg!("Surface Image Angle"),
                msg!("Surface Image Offset Across"),
                msg!("Surface Image Offset Up"),
            ],
        )
    };
    tile_fields(ui, d, model, x, key, labels, asked);
}

/// How big a tile of a texture or of an image fill is, how turned and moved: five fields, `labels`, a change made by the
/// `material` command's `key` once one is typed in.
fn tile_fields(
    ui: &mut Ui,
    d: &mut MaterialsDialog,
    model: &Model,
    x: &Texture,
    key: &'static str,
    labels: [&'static str; 5],
    asked: &mut Asked,
) {
    let units = model.units;
    if !d.typed.get(key).is_some_and(|(n, old, _)| *n == d.picked && old == x) {
        let typed = [
            units.length(x.size[0]),
            units.length(x.size[1]),
            format!("{}", x.angle),
            units.length(x.offset[0]),
            units.length(x.offset[1]),
        ];
        d.typed.insert(key, (d.picked.clone(), x.clone(), typed));
    }
    let picked = d.picked.clone();
    let Some((_, _, typed)) = d.typed.get_mut(key) else { return };
    let hint = |k: usize| if k == 2 { "°" } else { units.name() };
    let mut lost = None;
    let half = ((ui.available_width() - 12.0) / 2.0).max(60.0);
    let one = |ui: &mut Ui, k: usize, width: f32, text: &mut String| {
        let l = ui.label(t(labels[k]));
        let r =
            ui.add_sized([width, 28.0], TextEdit::singleline(text).hint_text(hint(k)).align(egui::Align2::LEFT_CENTER)).labelled_by(l.id);
        r.lost_focus()
    };
    let pair = |ui: &mut Ui, a: usize, texts: &mut [String; 5]| -> Option<usize> {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            let mut lost = None;
            for k in [a, a + 1] {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    if one(ui, k, half, &mut texts[k]) {
                        lost = Some(k);
                    }
                });
            }
            lost
        })
        .inner
    };
    ui.add_space(2.0);
    lost = lost.or(pair(ui, 0, typed));
    ui.add_space(7.0);
    // The angle has its label beside it, as a row of the form does.
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        let l = row_label(ui, t(labels[2]), LABEL);
        let r = ui.add_sized(
            [ui.available_width(), 28.0],
            TextEdit::singleline(&mut typed[2]).hint_text(hint(2)).align(egui::Align2::LEFT_CENTER),
        );
        if r.lost_focus() {
            lost = Some(2);
        }
        r.labelled_by(l.id);
    });
    ui.add_space(7.0);
    lost = lost.or(pair(ui, 3, typed));
    if let Some(k) = lost {
        let length = |i: usize| units.parse(&typed[i]);
        match (length(0), length(1), number(&typed[2]), length(3), length(4)) {
            (Some(w), Some(h), Some(a), Some(ox), Some(oy)) => {
                if [w, h, a, ox, oy] != [x.size[0], x.size[1], x.angle, x.offset[0], x.offset[1]] {
                    asked.run = Some(json!({"name": picked, key: {"size": [w, h], "angle": a, "offset": [ox, oy]}}));
                }
            }
            _ => asked.wrong = Some(tf("`{}` is not a size, an angle or an offset", &[&typed[k]])),
        }
    }
}

/// The right column's top: the cube, which a drag turns and a double click sets straight, and its patterns side by side.
fn preview(ui: &mut Ui, d: &mut MaterialsDialog, model: &Model, m: &Material) {
    title(ui, t("Preview"));
    let width = ui.available_width();
    let (rect, r) = ui.allocate_exact_size(vec2(width, BOX), Sense::click_and_drag());
    r.widget_info(|| WidgetInfo::labeled(Role::Image, true, t("Material preview")));
    let drag = r.drag_delta();
    if drag != egui::Vec2::ZERO {
        d.view[0] += f64::from(drag.x) * 0.01;
        d.view[1] = (d.view[1] + f64::from(drag.y) * 0.01).clamp(-1.5, 1.5);
    }
    if r.double_clicked() {
        d.view = CUBE_VIEW;
    }
    // A ground with a faint grid lying in axonometric, fading out from under the cube, for what is seen through it to show.
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 6.0, pal().surface);
    let turn = (d.view[0] - CUBE_VIEW[0]) as f32;
    let (sin, cos) = turn.sin_cos();
    let centre = rect.center() + vec2(0.0, 30.0);
    let ground = |x: f32, y: f32| {
        let (x, y) = (x * cos - y * sin, x * sin + y * cos);
        centre + vec2(x - y, (x + y) * 0.54)
    };
    let (reach, step) = (130.0_f32, 24.0_f32);
    let ink = crate::popup::soft_line();
    for axis in 0..2 {
        for line in -7..=7 {
            let fixed = line as f32 * step;
            let mut a = -reach;
            while a < reach {
                let at = |t: f32| if axis == 0 { ground(t, fixed) } else { ground(fixed, t) };
                let (p, q) = (at(a), at(a + 12.0));
                let m = (p.to_vec2() + q.to_vec2()) * 0.5 - centre.to_vec2();
                let far = ((m.x / 150.0).powi(2) + (m.y / 78.0).powi(2)).sqrt();
                let fade = (1.0 - far).clamp(0.0, 1.0);
                if fade > 0.0 {
                    painter.line_segment([p, q], Stroke::new(1.0, ink.gamma_multiply(fade)));
                }
                a += 12.0;
            }
        }
    }
    let key = format!("{:?}", (m.color, &m.texture, m.transparency, d.view));
    if d.cube.as_ref().is_none_or(|(k, _)| *k != key) {
        let pixels = cube(m, &model.images, CUBE, d.view);
        let image = ColorImage::from_rgba_unmultiplied([CUBE, CUBE], &pixels);
        d.cube = Some((key, ui.ctx().load_texture("material-cube", image, TextureOptions::LINEAR)));
    }
    if let Some((_, h)) = &d.cube {
        let at = Rect::from_center_size(rect.center(), vec2(CUBE as f32, CUBE as f32));
        painter.image(h.id(), at, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    }
    painter.rect_stroke(rect, 6.0, Stroke::new(1.0, crate::popup::soft_line()), StrokeKind::Inside);
    r.on_hover_text(t("Drag to turn it; double-click to set it straight"));
    ui.add_space(13.0);
    let tile = vec2((width - 9.0) / 2.0, 49.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 9.0;
        for (cut, label) in [(false, msg!("Surface")), (true, msg!("Cut"))] {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                match if cut { &m.cut_image } else { &m.surface_image } {
                    Some(x) => {
                        let picture = fill_tile(ui.ctx(), d, model, m, x, cut);
                        let (rect, _) = ui.allocate_exact_size(tile, Sense::hover());
                        paint_tile(ui, rect, picture);
                    }
                    None => {
                        let [fg, bg] = rows(m, cut);
                        let ink = |r: &Row| r.color.map_or(Color32::BLACK, rgb);
                        let layers = [((bg.pattern, bg.fill.as_ref()), ink(&bg)), ((fg.pattern, fg.fill.as_ref()), ink(&fg))];
                        pattern_tile(ui, tile, model, &layers);
                    }
                }
                ui.label(RichText::new(t(label)).small().color(pal().muted));
            });
        }
    });
}

/// The right column's rest: what the material holds of the parameters every material has, and of the project's.
fn parameters(ui: &mut Ui, d: &mut MaterialsDialog, model: &Model, asked: &mut Asked, show_units: bool) {
    let units = model.units;
    // What it holds itself, and a keynote's, held by its GUID.
    let held = bimcraft_core::materials::values(model, &d.picked);
    let own: Vec<(&String, ParameterKind)> =
        model.parameters.iter().filter(|(_, p)| p.categories.iter().any(|c| c == CATEGORY)).map(|(n, p)| (n, p.kind)).collect();
    let kinds = BUILT_IN.iter().map(|(n, k, _)| ((*n).to_string(), *k)).chain(own.iter().map(|(n, k)| ((*n).clone(), *k)));
    if !d.values.as_ref().is_some_and(|(n, v, _)| *n == d.picked && *v == held) {
        let typed = kinds.map(|(n, k)| {
            let text = held.get(&n).map_or_else(String::new, |v| parameter_text(k, v, model, show_units));
            (n, text)
        });
        d.values = Some((d.picked.clone(), held.clone(), typed.collect()));
    }
    let picked = d.picked.clone();
    let Some((_, _, typed)) = &mut d.values else { return };
    let mut field = |ui: &mut Ui, name: &str, shown: &str, kind: ParameterKind| {
        let l = ui.label(shown);
        if kind == ParameterKind::YesNo {
            let mut on = held.get(name).and_then(Value::as_bool).unwrap_or(false);
            if ui.checkbox(&mut on, "").labelled_by(l.id).changed() {
                asked.run = Some(json!({"name": picked, "parameters": {name: on}}));
            }
        } else if let Some(text) = typed.get_mut(name) {
            let r = ui.add(TextEdit::singleline(text).desired_width(150.0)).labelled_by(l.id);
            let was = held.get(name).map_or_else(String::new, |v| parameter_text(kind, v, model, show_units));
            if r.lost_focus() && *text != was {
                match parameter_value(kind, text, units) {
                    Ok(v) => asked.run = Some(json!({"name": picked, "parameters": {name: v}})),
                    Err(e) => asked.wrong = Some(format!("{shown}: {e}")),
                }
            }
        }
        ui.end_row();
    };
    for group in [msg!("Identity Data"), msg!("Product Information")] {
        ui.add_space(4.0);
        ui.label(RichText::new(t(group)).color(pal().muted));
        Grid::new(("material-parameters", group)).num_columns(2).spacing(vec2(8.0, 4.0)).min_col_width(90.0).show(ui, |ui| {
            for (n, k, _) in BUILT_IN.iter().filter(|(.., g)| *g == group) {
                field(ui, n, t(n), *k);
            }
        });
    }
    ui.add_space(4.0);
    ui.label(RichText::new(t("Project Parameters")).color(pal().muted));
    Grid::new("material-project-parameters").num_columns(2).spacing(vec2(8.0, 4.0)).min_col_width(90.0).show(ui, |ui| {
        for (n, k) in &own {
            field(ui, n, n, *k);
        }
    });
    drop(field);
    if let Some(m) = model.materials.get(&d.picked) {
        physical(ui, d, m, asked);
    }
    ui.add_space(4.0);
    match &mut d.adding {
        None => {
            if ui.button(t("Add Parameter")).clicked() {
                d.adding = Some((String::new(), ParameterKind::Text));
            }
        }
        Some((name, kind)) => {
            let l = ui.label(t("Parameter Name"));
            ui.add(TextEdit::singleline(name).desired_width(f32::INFINITY)).labelled_by(l.id);
            ui.horizontal(|ui| {
                let kinds = [
                    (ParameterKind::Text, msg!("Text")),
                    (ParameterKind::Number, msg!("Number")),
                    (ParameterKind::Integer, msg!("Integer")),
                    (ParameterKind::Length, msg!("Length")),
                    (ParameterKind::YesNo, msg!("Yes/No")),
                ];
                let shown = kinds.iter().find(|(k, _)| k == kind).map_or("", |(_, n)| t(n));
                ComboBox::from_id_salt("material-parameter-kind").selected_text(shown).width(90.0).show_ui(ui, |ui| {
                    for (k, n) in kinds {
                        ui.selectable_value(kind, k, t(n));
                    }
                });
                let name = name.trim().to_string();
                if ui.add_enabled(!name.is_empty(), Button::new(t("Add"))).clicked() {
                    // One the project has for other categories comes to materials too.
                    let mut categories = model.parameters.get(&name).map_or_else(Vec::new, |p| p.categories.clone());
                    categories.push(CATEGORY.to_string());
                    asked.parameter = Some(json!({"name": name, "kind": *kind, "categories": categories}));
                }
                if ui.button(t("Cancel")).clicked() {
                    asked.parameter = Some(Value::Null);
                }
            });
        }
    }
}

/// Format a non-zero physical quantity for the text box, or empty when unset (0).
fn physical_number(x: f64) -> String {
    if x > 0.0 { format!("{x}") } else { String::new() }
}

/// Optional physical properties (density, mass per m², structural grade) edited via the `material` command.
fn physical(ui: &mut Ui, d: &mut MaterialsDialog, m: &Material, asked: &mut Asked) {
    let matches = d.physical.as_ref().is_some_and(|(n, dens, mass, gr, _)| {
        *n == d.picked && dens.to_bits() == m.density.to_bits() && mass.to_bits() == m.mass_per_m2.to_bits() && *gr == m.grade
    });
    if !matches {
        let typed = [physical_number(m.density), physical_number(m.mass_per_m2), m.grade.clone().unwrap_or_default()];
        d.physical = Some((d.picked.clone(), m.density, m.mass_per_m2, m.grade.clone(), typed));
    }
    let picked = d.picked.clone();
    let Some((_, _, _, _, typed)) = &mut d.physical else { return };
    ui.add_space(4.0);
    ui.label(RichText::new(t("Physical")).color(pal().muted));
    Grid::new("material-physical").num_columns(2).spacing(vec2(8.0, 4.0)).min_col_width(90.0).show(ui, |ui| {
        let labels = [
            (t("Density (kg/m³)"), "density", physical_number(m.density)),
            (t("Mass per m² (kg/m²)"), "mass_per_m2", physical_number(m.mass_per_m2)),
        ];
        for (idx, (shown, key, was)) in labels.into_iter().enumerate() {
            let l = ui.label(shown);
            let text = &mut typed[idx];
            let r = ui.add(TextEdit::singleline(text).desired_width(150.0)).labelled_by(l.id);
            if r.lost_focus() && *text != was {
                let trimmed = text.trim();
                if trimmed.is_empty() {
                    asked.run = Some(json!({"name": picked, key: Value::Null}));
                } else if let Ok(v) = trimmed.parse::<f64>() {
                    asked.run = Some(json!({"name": picked, key: v}));
                } else {
                    asked.wrong = Some(format!("{shown}: enter a number"));
                }
            }
            ui.end_row();
        }
        let shown = t("Grade");
        let l = ui.label(shown);
        let text = &mut typed[2];
        let was = m.grade.as_deref().unwrap_or("");
        let r = ui.add(TextEdit::singleline(text).desired_width(150.0)).labelled_by(l.id);
        if r.lost_focus() && text.trim() != was {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                asked.run = Some(json!({"name": picked, "grade": Value::Null}));
            } else {
                asked.run = Some(json!({"name": picked, "grade": trimmed}));
            }
        }
        ui.end_row();
    });
}

impl BimApp {
    /// The file the user's collections of colours are kept in.
    fn colors_path(&self) -> Option<PathBuf> {
        match &self.favorites_path {
            Some(p) => Some(p.with_file_name("standard_colors.json")),
            None => standard_colors::default_path(),
        }
    }

    /// A `standard_color` command's parameters, for the file the app was told of, if it was.
    fn color_params(&self, mut p: Value) -> Value {
        if let Some(path) = self.favorites_path.as_ref().map(|f| f.with_file_name("standard_colors.json")) {
            p["path"] = json!(path);
        }
        p
    }

    /// CSV file `path` on its way in: its collection named as the file is, until the user says otherwise.
    pub(crate) fn import_colors(&mut self, path: PathBuf) {
        if let Some(c) = self.materials_dialog.as_mut().and_then(|d| d.colors.as_mut()) {
            let stem = path.file_stem().map_or_else(String::new, |s| s.to_string_lossy().into_owned());
            c.importing = Some((path, stem, String::new()));
            c.error = None;
        }
    }

    /// Materials open with its Standard Colors window over it, as New's Standard Color… opens it: for a test that can't press
    /// a button in a window of its own.
    #[cfg(test)]
    pub(crate) fn open_standard_colors(&mut self) {
        let mut d = MaterialsDialog::new(&self.session.model, self.favorites_path.as_ref());
        d.colors = Some(ColorPicker::new(self.colors_path().as_deref()));
        self.materials_dialog = Some(Box::new(d));
    }

    /// The Standard Colors window, over the Materials window.
    fn colors_window(&mut self, ctx: &Context, d: &mut MaterialsDialog) {
        let Some(mut c) = d.colors.take() else { return };
        let (mut close, mut make, mut ask_file, mut import, mut remove) = (false, None, false, None, None);
        let r = Modal::new(UiId::unique("standard-colors"), t("Standard Colors")).icon(crate::icons::Icon::Materials).width(520.0).show(
            ctx,
            |ui| {
                ui.horizontal(|ui| {
                    let l = ui.label(t("Collection"));
                    let shown = c.collections.get(c.shown).map_or("", |x| x.id.as_str()).to_string();
                    let combo = ComboBox::from_id_salt("standard-collection").selected_text(shown).width(170.0).show_ui(ui, |ui| {
                        for (k, x) in c.collections.iter().enumerate() {
                            if ui.selectable_label(k == c.shown, format!("{} ({})", x.id, x.colors.len())).clicked() {
                                (c.shown, c.code) = (k, None);
                            }
                        }
                    });
                    combo.response.labelled_by(l.id);
                    if ui.button(t("Import CSV…")).on_hover_text(t("A table of your own: code, name, #rrggbb")).clicked() {
                        ask_file = true;
                    }
                    let imported = c.collections.get(c.shown).filter(|x| x.imported).map(|x| x.id.clone());
                    if ui.add_enabled(imported.is_some(), Button::new(t("Remove"))).clicked() {
                        remove = imported;
                    }
                });
                if let Some((file, name, source)) = &mut c.importing {
                    ui.add_space(6.0);
                    ui.label(RichText::new(file.display().to_string()).small().color(pal().muted));
                    Grid::new("standard-import").num_columns(2).spacing(vec2(8.0, 4.0)).show(ui, |ui| {
                        let l = ui.label(t("Collection Name"));
                        ui.add(TextEdit::singleline(name).desired_width(320.0)).labelled_by(l.id);
                        ui.end_row();
                        let l = ui.label(t("Source"));
                        ui.add(TextEdit::singleline(source).desired_width(320.0)).labelled_by(l.id);
                        ui.end_row();
                    });
                    if ui.add_enabled(!name.trim().is_empty(), Button::new(t("Import"))).clicked() {
                        import = Some((file.clone(), name.trim().to_string(), source.trim().to_string()));
                    }
                }
                ui.add_space(6.0);
                let hint = t("Search by code or name");
                let search = ui.add(TextEdit::singleline(&mut c.search).hint_text(hint).desired_width(f32::INFINITY));
                search.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, hint));
                ui.add_space(4.0);
                let Some(x) = c.collections.get(c.shown) else { return };
                let found = x.search(c.search.trim());
                // From the main window's room, not the one this window has: that is only as tall as the dialog.
                let height = (crate::popup::room(ctx).y - 340.0).clamp(160.0, 380.0);
                ScrollArea::vertical().id_salt("standard-list").max_height(height).auto_shrink([false, false]).show_rows(
                    ui,
                    ROW,
                    found.len(),
                    |ui, range| {
                        for color in found.get(range).unwrap_or_default() {
                            let label = color.material_name(&x.id);
                            let on = c.code.as_ref() == Some(&color.code);
                            let (rect, row) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
                            row.widget_info(|| WidgetInfo::selected(Role::Button, true, on, &label));
                            if on || row.hovered() {
                                ui.painter().rect_filled(rect, 2.0, if on { pal().select_fill } else { pal().hover_fill });
                            }
                            let tile = Rect::from_min_size(rect.min + vec2(4.0, 4.0), vec2(36.0, ROW - 8.0));
                            ui.painter().rect_filled(tile, 2.0, rgb(color.rgb));
                            ui.painter().rect_stroke(tile, 2.0, Stroke::new(1.0, pal().border), StrokeKind::Inside);
                            let font = egui::TextStyle::Body.resolve(ui.style());
                            ui.painter().text(
                                pos2(tile.right() + 8.0, rect.center().y),
                                egui::Align2::LEFT_CENTER,
                                &label,
                                font,
                                pal().text,
                            );
                            if row.clicked() {
                                c.code = Some(color.code.clone());
                            }
                            if row.double_clicked() {
                                make = Some((x.id.clone(), color.code.clone()));
                            }
                        }
                    },
                );
                ui.add_space(6.0);
                ui.label(RichText::new(t("Colors are RGB approximations of standard colors.")).small().color(pal().muted));
                if !x.source.is_empty() {
                    ui.label(RichText::new(tf("Source: {}", &[lang::t(&x.source)])).small().color(pal().muted));
                }
                if let Some(e) = &c.error {
                    ui.colored_label(pal().error, e);
                }
                crate::popup::footer(ui, |ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        close = ui.button(t("Cancel")).clicked();
                        if ui.add_enabled(c.code.is_some(), Button::new(t("Create Material"))).clicked() {
                            make = c.code.clone().map(|code| (x.id.clone(), code));
                        }
                    });
                });
            },
        );
        if ask_file {
            let dialog = rfd::AsyncFileDialog::new().add_filter(t("CSV Files"), &["csv", "txt"]);
            self.ask_file(ctx, dialog, false, |app, path| app.import_colors(path));
        }
        if let Some((file, name, source)) = import {
            let p = self.color_params(json!({"action": "import", "collection": name, "file": file, "source": source, "replace": true}));
            // The user's own file, not the project: done here, on a Co-Work guest's machine too.
            match Session::new().execute("standard_color", &p) {
                Ok(_) => {
                    c = ColorPicker::new(self.colors_path().as_deref());
                    c.shown = c.collections.iter().position(|x| x.id == name).unwrap_or(0);
                }
                Err(e) => c.error = Some(e),
            }
        }
        if let Some(name) = remove {
            let p = self.color_params(json!({"action": "remove", "collection": name}));
            match Session::new().execute("standard_color", &p) {
                Ok(_) => c = ColorPicker::new(self.colors_path().as_deref()),
                Err(e) => c.error = Some(e),
            }
        }
        if let Some((collection, code)) = make {
            let x = c.collections.iter().find(|x| x.id == collection);
            let color = x.and_then(|x| x.colors.iter().find(|k| k.code == code).map(|k| (k.material_name(&x.id), k.rgb)));
            if let Some((name, [r, g, b])) = color {
                // A plain `material`, which a Co-Work guest's window sends to the host.
                let hex = format!("#{r:02x}{g:02x}{b:02x}");
                let p = json!({"name": name, "color": hex, "surface": "solid", "surface_color": hex, "cut": "solid", "cut_color": hex});
                let project = Arc::clone(&self.session.model);
                let there = d.draft(&project).scratch.model.materials.contains_key(&name);
                if there || self.change_material(d, "material", p) {
                    d.pick(name);
                    close = true;
                }
            }
        }
        if !(close || r.should_close()) {
            d.colors = Some(c);
        }
    }

    /// The picture at `path` as material `material`'s image fill, of its cut or of its surfaces; what goes wrong said in the
    /// window.
    pub(crate) fn load_fill_image(&mut self, material: &str, cut: bool, path: &Path) {
        let key = if cut { "cut_image" } else { "surface_image" };
        self.load_picture(json!({"name": material, key: {"path": path.to_string_lossy()}}));
    }

    /// A `material` command that brings a picture in, once its file was picked: into the window's draft, or nowhere when the
    /// window was closed meanwhile.
    fn load_picture(&mut self, p: Value) {
        let Some(mut d) = self.materials_dialog.take() else { return };
        self.change_material(&mut d, "material", p);
        self.materials_dialog = Some(d);
    }

    /// Runs `command` on window `d`'s draft of the project, and says in the status bar too what is wrong: whether it went.
    fn change_material(&mut self, d: &mut MaterialsDialog, command: &'static str, p: Value) -> bool {
        let ok = d.change(&self.session.model, command, p);
        self.status = match &d.error {
            Some(e) => Status { text: e.clone(), error: true, folders: Vec::new() },
            None => Status::default(),
        };
        ok
    }

    /// OK: what was changed in window `d` done to the project, one undo step, then the stars to the user's favorites. False when
    /// the project refused it, which the window says and stays open.
    fn apply_materials(&mut self, d: &mut MaterialsDialog) -> bool {
        let commands = d.draft.as_ref().map(|x| x.commands.clone()).unwrap_or_default();
        if !commands.is_empty() {
            // A Co-Work guest's picture goes to the host by itself, with its file, which a batch can't carry.
            let files = matches!(self.cowork, Some(crate::cowork::Live::Guest(_)))
                && commands.iter().any(|(c, p)| matches!(cowork::place(c, p), Place::Refused(_)));
            let mut done = Ok(());
            if files {
                while let Some((c, p)) = d.draft.as_ref().and_then(|x| x.commands.first().cloned()) {
                    done = self.exec(c, &p).map(drop);
                    if done.is_err() {
                        break;
                    }
                    // Done: not to be asked again if a later one is refused.
                    if let Some(x) = d.draft.as_mut() {
                        x.commands.remove(0);
                    }
                }
            } else {
                done = self.exec_batch("Materials", &commands).map(drop);
            }
            if let Err(e) = done {
                self.status = Status { text: e.clone(), error: true, folders: Vec::new() };
                d.error = Some(e);
                return false;
            }
            d.draft = None;
            self.status = Status::default();
        }
        let (on, off): (Vec<String>, Vec<String>) =
            (d.starred.difference(&d.kept).cloned().collect(), d.kept.difference(&d.starred).cloned().collect());
        for (action, name) in on.into_iter().map(|n| ("save", n)).chain(off.into_iter().map(|n| ("delete", n))) {
            let p = self.favorite_params(action, "material", &name);
            if self.run("favorite", p).is_none() {
                d.error = Some(self.status.text.clone());
                return false;
            }
            if action == "save" {
                d.kept.insert(name);
            } else {
                d.kept.remove(&name);
            }
        }
        true
    }

    /// The Materials window: Manage > Materials. It shows and changes a draft of the project, which OK makes the project's.
    pub(crate) fn materials_window(&mut self, ctx: &Context) {
        let Some(mut d) = self.materials_dialog.take() else { return };
        let model = Arc::clone(&d.draft(&self.session.model).scratch.model);
        let mut asked = Asked::default();
        let (mut ok, mut close) = (false, false);
        let released = ctx.input(|i| !i.pointer.any_down());
        d.look(&model);
        let r = Modal::new(UiId::unique("materials"), t("Materials"))
            .icon(crate::icons::Icon::Materials)
            .width(WIDTH)
            .resizable_height()
            .show(ctx, |ui| {
                if d.finishing
                    && let Some(id) = ui.memory(|m| m.focused())
                {
                    ui.memory_mut(|m| m.surrender_focus(id));
                }
                {
                    // As tall as the window lets the dialog be, so the columns fill it; on a short screen, tall enough to use. From the
                    // Family Editor a note stands over them, in a band of its own that starts at the title's hairline.
                    let gap = crate::popup::gap(ctx);
                    let band = if d.from_family { 40.0 } else { 0.0 };
                    // (A widget's own spacing follows the row, and the footer's gap after it.)
                    let spacing = ui.spacing().item_spacing.y;
                    let total = crate::popup::body_room(ui) - spacing;
                    let line = ui.available_rect_before_wrap();
                    let (row, _) = ui.allocate_exact_size(vec2(line.width(), total.max(300.0 + band)), Sense::hover());
                    // The columns run from the title's hairline (or the note's band) to the footer's and out to the window's edges, as
                    // the Studio dialog sets them: the list and the preview on the chrome's ground, the form between them on the dialog's.
                    let (edge_left, edge_right) = (line.left() - crate::popup::PAD, line.right() + crate::popup::PAD);
                    let title_line = crate::popup::title_line(ctx);
                    let top = title_line.map_or(row.top() - gap, |y| y + 1.0) + band;
                    if d.from_family {
                        // A child of its own, which takes nothing from the dialog's layout: a widget placed above the row would
                        // take the cursor back up with it.
                        let at = Rect::from_min_size(pos2(line.left(), top - band), vec2(line.width(), band));
                        let mut note = ui.new_child(egui::UiBuilder::new().max_rect(at).layout(Layout::left_to_right(Align::Center)));
                        note.label(RichText::new(t(crate::editor::PROJECT_NOTE_MATERIALS)).strong());
                    }
                    let whole = Rect::from_min_max(pos2(edge_left, top), pos2(edge_right, row.bottom() + spacing + gap));
                    let (list, side) = (LIST.min(whole.width() * 0.26), SIDE.min(whole.width() * 0.32));
                    let lib = Rect::from_min_max(whole.min, pos2(whole.left() + list, whole.bottom()));
                    let aside = Rect::from_min_max(pos2(whole.right() - side, whole.top()), whole.max);
                    let clip = ctx.content_rect();
                    let out = ui.painter().clone().with_clip_rect(clip);
                    out.rect_filled(lib, 0.0, pal().panel);
                    out.rect_filled(aside, 0.0, pal().panel);
                    // The columns' top is a hairline across, as the title's is, whatever stands above it.
                    out.hline(whole.x_range(), whole.top(), Stroke::new(1.0, crate::popup::soft_line()));
                    out.vline(lib.right(), lib.y_range(), Stroke::new(1.0, crate::popup::soft_line()));
                    out.vline(aside.left(), aside.y_range(), Stroke::new(1.0, crate::popup::soft_line()));
                    library(ui, lib, &mut d, &model, &mut asked);
                    let picked = model.materials.get(&d.picked);
                    let middle = Rect::from_min_max(
                        pos2(lib.right() + 1.0 + 23.0, whole.top() + 16.0),
                        pos2(aside.left() - 23.0, whole.bottom() - 16.0),
                    );
                    // The scroll bar stands in the margin beside the column, so what scrolls is as wide with it as without.
                    let bar = vec2(ui.spacing().scroll.allocated_width(), 0.0);
                    let mut form = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(middle.min, middle.max + bar)));
                    form.set_clip_rect(clip);
                    ScrollArea::vertical().id_salt("material-settings").auto_shrink([false, false]).show(&mut form, |ui| {
                        ui.set_max_width(middle.width());
                        if let Some(m) = picked {
                            settings(ui, &mut d, &model, m, &mut asked, released);
                        }
                    });
                    let inner = Rect::from_min_max(
                        pos2(aside.left() + 1.0 + 18.0, whole.top() + 16.0),
                        pos2(aside.right() - 18.0, whole.bottom() - 16.0),
                    );
                    let mut right = ui.new_child(egui::UiBuilder::new().max_rect(inner));
                    right.set_clip_rect(clip);
                    if let Some(m) = picked {
                        preview(&mut right, &mut d, &model, m);
                        heading(&mut right, t("Parameters"));
                        let mut values =
                            right.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(right.cursor().min, inner.max + bar)));
                        ScrollArea::vertical().id_salt("material-values").auto_shrink([false, false]).show(&mut values, |ui| {
                            ui.set_max_width(inner.width());
                            parameters(ui, &mut d, &model, &mut asked, self.show_units);
                        });
                    }
                }
                crate::popup::footer(ui, |ui| {
                    ui.horizontal(|ui| {
                        // It works on the project, so what waits here is settled first.
                        asked.assets = ui
                            .add_enabled(!d.changed(), Button::new(t("Asset Manager…")))
                            .on_hover_text(t("Where each material is used, and materials from a file or a library"))
                            .on_disabled_hover_text(t("Press OK or Cancel first: it shows the project, without the changes made here"))
                            .clicked();
                        asked.favorites = ui.button(t("Favorites…")).clicked();
                        // The project's switch, not the picked material's: down here, away from what is.
                        ui.add_space(10.0);
                        let mut on = model.material_priorities;
                        let tip = t(
                            "Walls, floors, roofs, ceilings, columns, beams and footings of this project cut each other by their materials' priorities, in every view. A pair joined with Join Geometry keeps that order.",
                        );
                        if ui.checkbox(&mut on, t("Priority-based intersections")).on_hover_text(tip).changed() {
                            asked.priorities = Some(on);
                        }
                        if let Some(e) = &d.error {
                            ui.colored_label(pal().error, e);
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            close = ui.button(t("Cancel")).clicked();
                            ok = ui.add(crate::popup::primary(t("OK"))).clicked();
                        });
                    });
                });
            });
        self.colors_window(ctx, &mut d);
        if asked.colors {
            d.colors = Some(ColorPicker::new(self.colors_path().as_deref()));
        }
        if let Some(text) = asked.wrong {
            d.error = Some(text.clone());
            self.status = Status { text, error: true, folders: Vec::new() };
        }
        if let Some((name, on)) = asked.star {
            if on {
                d.starred.insert(name);
            } else {
                d.starred.remove(&name);
            }
        }
        if asked.favorites {
            self.open_favorites();
        }
        if asked.assets {
            close = true;
            self.open_assets_on(ctx, crate::asset_manager::Source::Project, Some("material"), crate::asset_manager::Back::Stay);
        }
        match asked.parameter {
            Some(Value::Null) => d.adding = None,
            Some(p) => {
                if self.change_material(&mut d, "parameter", p) {
                    d.adding = None;
                    d.values = None;
                }
            }
            None => {}
        }
        if let Some(on) = asked.priorities {
            self.change_material(&mut d, "material_priorities", json!({"on": on}));
        }
        let ran = asked.run.is_some();
        if let Some(p) = asked.run {
            // A star given here goes with a new name, and with the material when it is deleted.
            let (old, new) = (p["name"].as_str().map(String::from), p["rename"].as_str().map(String::from));
            let gone = p["delete"] == json!(true);
            if self.change_material(&mut d, "material", p) {
                if old.is_some_and(|n| (gone || new.is_some()) && !d.kept.contains(&n) && d.starred.remove(&n)) {
                    d.starred.extend(new);
                }
            } else {
                asked.picked = None;
            }
        }
        if asked.picture {
            let material = d.picked.clone();
            let dialog = rfd::AsyncFileDialog::new().add_filter(t("Pictures"), &["jpg", "jpeg", "png", "webp"]);
            self.ask_file(ctx, dialog, false, move |app, path| {
                app.load_picture(json!({"name": material, "texture": {"kind": "image", "path": path.to_string_lossy()}}));
            });
        }
        if let Some(cut) = asked.fill_picture {
            let material = d.picked.clone();
            let dialog = rfd::AsyncFileDialog::new().add_filter(t("Pictures"), &["jpg", "jpeg", "png", "webp"]);
            self.ask_file(ctx, dialog, false, move |app, path| app.load_fill_image(&material, cut, &path));
        }
        let shown = Arc::clone(&d.draft(&self.session.model).scratch.model);
        if let Some(n) = asked.picked {
            d.pick(n);
        } else if !shown.materials.contains_key(&d.picked) {
            d.pick(shown.materials.keys().next().cloned().unwrap_or_default());
        } else if released && !ran {
            d.pending.clear();
            d.clear = None;
            d.strong = None;
        }
        close |= r.should_close();
        // OK takes in what is still being typed first: its field lets go of the keyboard at the start of the next frame, which
        // runs what it holds. What was typed wrong is said then, and the window stays.
        if d.finishing && !close {
            d.finishing = false;
            close = d.error.is_none() && self.apply_materials(&mut d);
        }
        if ok && !close {
            d.finishing = true;
            d.error = None;
            ctx.request_repaint();
        }
        if !close {
            self.materials_dialog = Some(d);
        }
    }
}
