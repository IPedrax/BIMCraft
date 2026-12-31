//! The welcome: six pages a newcomer steps through the first time the window opens, before there is a settings file. What BIMCraft
//! is, then the layout, the colours, the preset, and the keys, each choice put on the window behind the dialog as it is made, and a last
//! page saying where to change them. Next goes on, the dots go anywhere, and the corner's × puts the defaults back. Nothing is
//! written until it ends; then the settings file is there, and the welcome never comes again.
//!
//! Its pictures are drawn here, in the colours they speak of: the logo building itself (`house`, after `assets/app-icon/bimcraft.svg`)
//! and the small windows of the layouts and the themes (`window`).

use bimcraft_core::render;
use bimcraft_i18n::msg;
use egui::{
    Align, Align2, Color32, Context, FontId, Id, Layout, Painter, Pos2, Rect, Response, RichText, ScrollArea, Sense, Shape, Stroke,
    StrokeKind, ThemePreference, Ui, UiBuilder, Vec2, WidgetInfo, pos2, vec2,
};

use crate::dock::Docking;
use crate::icons::{self, Icon};
use crate::lang::{t, tf};
use crate::orbit::OrbitModifier;
use crate::presets::Discipline;
use crate::settings::{THEMES, ThemeChoice};
use crate::shortcuts::{self, PresetChoice, Shortcuts};
use crate::style::{self, Profile, Scheme, pal};
use crate::{BimApp, Sheet};

pub const WEBSITE: &str = "https://bimcraft.app";
pub const WIKI: &str = "https://github.com/IPedrax/BIMCraft/wiki";
pub const CONTRIBUTING: &str = "https://github.com/IPedrax/BIMCraft/wiki/Contributing";

/// The dialog's page, points: every page is as big, so Next stays under the pointer.
const PAGE: Vec2 = vec2(668.0, 404.0);
/// The room at a page's sides.
const SIDE: f32 = 14.0;
/// How long the logo takes to build itself, and a page to come in, seconds.
const BUILD: f64 = 2.4;
const FADE: f64 = 0.22;

pub(crate) enum Splash {
    Pending,
    Playing(f64),
}

impl BimApp {
    /// Only the desktop launch requests a replay. Opening projects never restarts it.
    pub fn start_animated_splash(&mut self) {
        if self.show_animated_splash && self.welcome.is_none() {
            self.splash_started = Some(Splash::Pending);
        }
    }

    pub(crate) fn startup_splash(&mut self, ctx: &Context) {
        let Some(start) = &mut self.splash_started else { return };
        let now = ctx.input(|i| i.time);
        let age = match start {
            Splash::Pending => {
                *start = Splash::Playing(now);
                0.0
            }
            Splash::Playing(since) => now - *since,
        };
        if age >= BUILD + 0.45 {
            self.splash_started = None;
            ctx.request_repaint();
            return;
        }
        let response = egui::Modal::new(Id::unique("animated-startup")).show(ctx, |ui| {
            ui.set_width(268.0);
            ui.vertical_centered(|ui| {
                ui.add_space(20.0);
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(206.0), Sense::hover());
                house(ui.painter(), rect, age);
                ui.add_space(8.0);
                ui.label(RichText::new("BIMCraft").size(26.0).strong());
                ui.add_space(18.0);
            });
        });
        if response.should_close() || ctx.input(|i| i.pointer.any_click()) {
            self.splash_started = None;
        }
        ctx.request_repaint();
    }
}

/// A page of the welcome.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Page {
    Hello,
    Layout,
    Colours,
    Preset,
    Keys,
    Done,
}

impl Page {
    pub(crate) const ALL: [Page; 6] = [Page::Hello, Page::Layout, Page::Colours, Page::Preset, Page::Keys, Page::Done];

    /// What its dot is called.
    fn name(self) -> &'static str {
        match self {
            Page::Hello => msg!("Welcome"),
            Page::Layout => msg!("Layout"),
            Page::Colours => msg!("Colours"),
            Page::Preset => msg!("Preset"),
            Page::Keys => msg!("Keys"),
            Page::Done => msg!("Ready"),
        }
    }

    fn next(self) -> Option<Page> {
        let i = Page::ALL.iter().position(|p| *p == self)?;
        Page::ALL.get(i + 1).copied()
    }
}

/// The welcome while it is open.
pub(crate) struct Welcome {
    pub(crate) page: Page,
    /// Pages turned so far: each turn plays its page in from the start.
    turns: u32,
    /// Whether the user picked the shortcuts: until then they follow the layout.
    keys_picked: bool,
    /// Whether the start page waits behind it, put away so the window's layout shows.
    home: bool,
    before: Before,
}

impl Welcome {
    /// The welcome over a project just opened: no start page to go back to.
    pub(crate) fn over_a_project(mut self) -> Welcome {
        self.home = false;
        self
    }
}

/// What the window was before the welcome changed it: the defaults, which the × puts back.
struct Before {
    profile: Profile,
    docking: Docking,
    other_dock: Option<Docking>,
    discipline: Discipline,
    theme: ThemePreference,
    light_canvas: bool,
    scheme: Scheme,
    shortcuts: Shortcuts,
    shortcut_preset: Option<String>,
    orbit: OrbitModifier,
    /// Whether the project had a 3D tab: the Archicad workspace opens one the first time.
    tab_3d: bool,
}

/// What a page asks for, done once it is drawn.
#[derive(Clone, Copy)]
enum Act {
    Turn(Page),
    Layout(Profile),
    Theme(ThemeChoice),
    Discipline(Discipline),
    Keys(shortcuts::Profile),
    Orbit(OrbitModifier),
    Finish,
}

/// What the window wears now, for the pages to show as picked.
struct Now {
    profile: Profile,
    theme: (ThemePreference, bool, Scheme),
    discipline: Discipline,
    keys: shortcuts::Profile,
    orbit: OrbitModifier,
}

impl BimApp {
    /// Opens the welcome over the window: the desktop's `main` does, the first time (`settings::first_run`).
    pub fn show_welcome(&mut self) {
        let before = Before {
            profile: self.profile,
            docking: self.docking.clone(),
            other_dock: self.ac.other_dock.clone(),
            discipline: self.discipline,
            theme: self.theme_wanted.unwrap_or(ThemePreference::System),
            light_canvas: self.light_canvas,
            scheme: self.scheme,
            shortcuts: self.shortcuts.clone(),
            shortcut_preset: self.active_shortcut_preset.clone(),
            orbit: self.orbit_modifier,
            tab_3d: self.views.contains(&Sheet::View3D),
        };
        let home = std::mem::take(&mut self.home.shown);
        self.welcome = Some(Welcome { page: Page::Hello, turns: 0, keys_picked: false, home, before });
    }

    /// The welcome, while it is open: its page, the dots and Next.
    pub(crate) fn welcome_window(&mut self, ctx: &Context) {
        let Some(w) = &self.welcome else { return };
        let (page, turns) = (w.page, w.turns);
        let now = Now {
            profile: self.profile,
            theme: (ctx.options(|o| o.theme_preference), self.light_canvas, self.scheme),
            discipline: self.discipline,
            keys: self.shortcuts.profile,
            orbit: self.orbit_modifier,
        };
        let mut act = None;
        // Not dimmed: the window behind is what the pages change.
        let r = crate::popup::Modal::new(Id::unique("welcome"), t("Welcome")).icon(Icon::Home).width(PAGE.x).over_the_window().show(
            ctx,
            |ui| {
                // Smaller where the window is, and then the page scrolls.
                let size = vec2(ui.available_width(), PAGE.y.min(crate::popup::body_room(ui)));
                let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                let age = age(ui, turns);
                let mut inner = ui.new_child(UiBuilder::new().max_rect(rect.shrink2(vec2(SIDE, 0.0))).id_salt(("welcome", turns)));
                inner.set_opacity(((age / FADE) as f32).clamp(0.0, 1.0));
                ScrollArea::vertical().auto_shrink([false, false]).show(&mut inner, |ui| match page {
                    Page::Hello => hello(ui, age),
                    Page::Layout => layouts(ui, &now, &mut act),
                    Page::Colours => colours(ui, &now, &mut act),
                    Page::Preset => disciplines(ui, &now, &mut act),
                    Page::Keys => keys(ui, &now, &mut act),
                    Page::Done => done(ui, age),
                });
                crate::popup::footer(ui, |ui| foot(ui, page, &mut act));
            },
        );
        if r.should_close() {
            self.leave_welcome(ctx);
        } else if let Some(act) = act {
            self.welcome_act(ctx, act);
        }
    }

    fn welcome_act(&mut self, ctx: &Context, act: Act) {
        match act {
            Act::Turn(page) => {
                if let Some(w) = &mut self.welcome {
                    (w.page, w.turns) = (page, w.turns + 1);
                }
            }
            Act::Layout(profile) => self.welcome_layout(profile),
            Act::Theme(choice) => self.pick_theme(ctx, choice),
            Act::Discipline(d) => self.pick_discipline(d),
            Act::Keys(p) => {
                self.shortcuts = Shortcuts::defaults(p);
                // Named, so the set stays the user's pick when the layout changes later.
                self.active_shortcut_preset = Some(PresetChoice::BuiltIn(p).key());
                shortcuts::publish(&self.shortcuts);
                if let Some(w) = &mut self.welcome {
                    w.keys_picked = true;
                }
            }
            Act::Orbit(m) => self.orbit_modifier = m,
            Act::Finish => self.end_welcome(),
        }
        ctx.request_repaint();
    }

    /// The window in `profile`'s own layout, its palettes where that profile has them, with the shortcuts that go with it.
    fn welcome_layout(&mut self, profile: Profile) {
        self.change_profile(profile);
        self.docking = Docking::of(profile);
        // Nothing of the user's to come back to yet: each layout tried starts as at first.
        self.ac.other_dock = None;
        if profile != Profile::Archicad {
            self.close_workspace_tab();
        }
        if self.welcome.as_ref().is_some_and(|w| !w.keys_picked) {
            let keys = if profile == Profile::Archicad { shortcuts::Profile::Archicad } else { shortcuts::Profile::BimCraft };
            self.shortcuts = Shortcuts::defaults(keys);
            shortcuts::publish(&self.shortcuts);
        }
    }

    /// The Archicad workspace opens a 3D tab of its own the first time: left again, it takes the tab with it.
    fn close_workspace_tab(&mut self) {
        self.ac.entered = false;
        let had = self.welcome.as_ref().is_none_or(|w| w.before.tab_3d);
        if !had && self.sheet != Sheet::View3D && self.front != Sheet::View3D {
            self.views.retain(|v| *v != Sheet::View3D);
        }
    }

    /// The ×: the defaults back, and the welcome over.
    fn leave_welcome(&mut self, ctx: &Context) {
        self.close_workspace_tab();
        if let Some(w) = &self.welcome {
            let b = &w.before;
            (self.profile, self.docking, self.ac.other_dock) = (b.profile, b.docking.clone(), b.other_dock.clone());
            (self.light_canvas, self.scheme, self.orbit_modifier) = (b.light_canvas, b.scheme, b.orbit);
            (self.shortcuts, self.active_shortcut_preset) = (b.shortcuts.clone(), b.shortcut_preset.clone());
            ctx.set_theme(b.theme);
            shortcuts::publish(&self.shortcuts);
            let discipline = b.discipline;
            self.pick_discipline(discipline);
        }
        self.end_welcome();
    }

    /// The welcome over: the start page back if it waited, and the settings written, changed or not, so it stays over.
    fn end_welcome(&mut self) {
        if let Some(w) = self.welcome.take() {
            self.home.shown |= w.home;
            self.settings_kept = None;
        }
    }
}

/// How long the page turned to `turns` turns in has been up, seconds; the frames it needs asked for while it comes in.
fn age(ui: &Ui, turns: u32) -> f64 {
    let now = ui.input(|i| i.time);
    let since = ui.data_mut(|d| *d.get_temp_mut_or_insert_with(Id::unique(("welcome-since", turns)), || now));
    let age = now - since;
    if age < BUILD {
        ui.ctx().request_repaint();
    }
    age
}

/// 0 before `from`, 1 after `to`, easing out between.
fn ease(age: f64, from: f64, to: f64) -> f32 {
    let x = (((age - from) / (to - from)) as f32).clamp(0.0, 1.0);
    1.0 - (1.0 - x).powi(3)
}

fn title(ui: &mut Ui, text: &str, about: &str) {
    ui.add_space(4.0);
    ui.vertical_centered(|ui| {
        ui.label(RichText::new(text).font(style::semibold(21.0)));
        ui.add_space(2.0);
        ui.label(RichText::new(about).color(pal().muted));
    });
    ui.add_space(14.0);
}

fn hello(ui: &mut Ui, age: f64) {
    ui.vertical_centered(|ui| {
        ui.add_space(2.0);
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(172.0), Sense::hover());
        house(ui.painter(), rect, age);
        ui.add_space(10.0);
        ui.scope(|ui| {
            ui.set_opacity(ease(age, 1.3, 1.9));
            ui.label(RichText::new("BIMCraft").font(style::semibold(30.0)));
            ui.label(RichText::new(t("Free, open-source building information modeling")).size(15.0).color(pal().accent_ink));
        });
        ui.add_space(10.0);
        ui.scope(|ui| {
            ui.set_opacity(ease(age, 1.6, 2.2));
            ui.set_max_width(500.0);
            ui.label(t(
                "Model a building with walls, floors, roofs and rooms that know about each other, draw its plans, sections and sheets from the model, and exchange it as IFC. The community builds it, and you can too.",
            ));
            ui.add_space(12.0);
            // Three links in a row, centred by what they measure.
            let links = [(t("Website"), WEBSITE), (t("Wiki"), WIKI), (t("How to contribute"), CONTRIBUTING)];
            let font = egui::TextStyle::Body.resolve(ui.style());
            let gap = 28.0;
            let wide: f32 = links.iter().map(|(l, _)| ui.painter().layout_no_wrap(l.to_string(), font.clone(), pal().text).size().x).sum();
            ui.horizontal(|ui| {
                ui.add_space(((ui.available_width() - wide - gap * 2.0) / 2.0).max(0.0));
                ui.spacing_mut().item_spacing.x = gap;
                for (label, url) in links {
                    ui.hyperlink_to(label, url).on_hover_text(url);
                }
            });
        });
    });
}

fn layouts(ui: &mut Ui, now: &Now, act: &mut Option<Act>) {
    title(ui, t("Pick your layout"), t("The window behind changes as you choose"));
    ui.add_space(10.0);
    cards(ui, 3, vec2(205.0, 238.0), |ui, i, size| {
        let (profile, name, about) = [
            (Profile::BimCraft, "BIMCraft", msg!("The tools in a palette on the left, the Inspector and the Navigator on the right")),
            (Profile::Rev, msg!("Revit-like"), msg!("A ribbon over the view, Properties and the Project Browser on the left")),
            (
                Profile::Archicad,
                msg!("Archicad-like"),
                msg!("Menus and an Info Box over the view, a Toolbox on the left, the Navigator on the right"),
            ),
        ][i];
        let r = card(ui, size, now.profile == profile, t(name), Some(t(about)), |p, rect| {
            window(p, rect, profile, pal(), style::canvas_dark());
        });
        if r.clicked() {
            *act = Some(Act::Layout(profile));
        }
    });
}

fn colours(ui: &mut Ui, now: &Now, act: &mut Option<Act>) {
    title(ui, t("Pick your colours"), t("The window behind changes as you choose"));
    let size = vec2(151.0, 136.0);
    let mut one = |ui: &mut Ui, choice: ThemeChoice, size: Vec2| {
        let r = card(ui, size, choice.is(now.theme), &choice.name(), None, |p, rect| {
            let draw = |p: &Painter, dark: bool| {
                let look = style::Look { scheme: choice.scheme, ..style::Look::default() };
                window(p, rect, now.profile, style::palette(dark, look), dark && !choice.light_canvas);
            };
            match choice.theme {
                ThemePreference::Light => draw(p, false),
                ThemePreference::Dark => draw(p, true),
                // Half of each: which it is, the system says.
                ThemePreference::System => {
                    draw(p, false);
                    draw(&p.with_clip_rect(p.clip_rect().intersect(rect.with_min_x(rect.center().x))), true);
                }
            }
        });
        if r.clicked() {
            *act = Some(Act::Theme(choice));
        }
    };
    let (first, rest) = THEMES.split_at(4);
    cards(ui, first.len(), size, |ui, i, size| one(ui, first[i], size));
    ui.add_space(10.0);
    // Five of them: narrower, and as much lower as their pictures come out.
    cards(ui, rest.len(), vec2(118.0, 114.0), |ui, i, size| one(ui, rest[i], size));
}

fn disciplines(ui: &mut Ui, now: &Now, act: &mut Option<Act>) {
    title(ui, t("What do you work on?"), t("Your preset says which tabs the window shows; every tool stays in Find"));
    for d in Discipline::ALL {
        let icon = match d {
            Discipline::Architecture => Icon::Wall,
            Discipline::Mep => Icon::Pipe,
            Discipline::Structural => Icon::Beam,
            Discipline::Landscape => Icon::Mass,
            Discipline::Team => Icon::Cowork,
        };
        if row(ui, now.discipline == d, Some(icon), t(d.name()), t(d.about()), 50.0).clicked() {
            *act = Some(Act::Discipline(d));
        }
        ui.add_space(6.0);
    }
}

fn keys(ui: &mut Ui, now: &Now, act: &mut Option<Act>) {
    title(ui, t("Your keys"), t("Every shortcut can be changed later, one by one"));
    ui.label(RichText::new(t("Keyboard shortcuts")).font(style::semibold(13.5)));
    ui.add_space(4.0);
    for (p, about) in [
        (shortcuts::Profile::BimCraft, msg!("Two letters for a tool, as WA for a wall, and chords for files, views and editing")),
        (shortcuts::Profile::Revit, msg!("Two letters for a tool, and only a few chords")),
        (shortcuts::Profile::Archicad, msg!("BIMCraft's, with the function keys for views and Archicad's chords for editing")),
    ] {
        if row(ui, now.keys == p, None, p.name(), t(about), 44.0).clicked() {
            *act = Some(Act::Keys(p));
        }
        ui.add_space(5.0);
    }
    ui.add_space(8.0);
    ui.label(RichText::new(t("Orbit the 3D view")).font(style::semibold(13.5)));
    ui.label(
        RichText::new(t("Hold this key and drag with the primary button; Shift and the middle button always orbit")).color(pal().muted),
    );
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 18.0;
        for (m, name) in orbit_keys(cfg!(target_os = "macos")) {
            // The Mac's key is none elsewhere, where it never comes.
            let picked = if cfg!(target_os = "macos") || now.orbit != OrbitModifier::Command { now.orbit } else { OrbitModifier::Off };
            if ui.radio(picked == m, t(name)).clicked() {
                *act = Some(Act::Orbit(m));
            }
        }
    });
}

/// A Mac key by its name alone: the window's fonts lack two of the symbols that `OrbitModifier::name` adds.
fn mac_key(m: OrbitModifier) -> &'static str {
    match m {
        OrbitModifier::Off => msg!("No key"),
        OrbitModifier::Option => "Option",
        OrbitModifier::Control => "Control",
        OrbitModifier::Command => "Command",
        OrbitModifier::Shift => "Shift",
    }
}

/// The keys that can orbit on this system, by the names its keyboard has.
fn orbit_keys(mac: bool) -> Vec<(OrbitModifier, &'static str)> {
    if mac {
        return OrbitModifier::ALL.into_iter().map(|m| (m, mac_key(m))).collect();
    }
    vec![
        (OrbitModifier::Off, msg!("No key")),
        (OrbitModifier::Option, "Alt"),
        (OrbitModifier::Control, "Ctrl"),
        (OrbitModifier::Shift, "Shift"),
    ]
}

fn done(ui: &mut Ui, age: f64) {
    ui.vertical_centered(|ui| {
        ui.add_space(10.0);
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(112.0), Sense::hover());
        house(ui.painter(), rect, BUILD);
        // A tick over the finished house, drawn as it comes in.
        let badge = rect.right_bottom() - vec2(14.0, 14.0);
        let grow = ease(age, 0.15, 0.55);
        ui.painter().circle(badge, 17.0 * grow, pal().accent, Stroke::new(3.0 * grow, pal().panel));
        let [a, b, c] = [vec2(-7.0, 0.0), vec2(-2.0, 5.0), vec2(7.0, -5.0)].map(|v| badge + v * grow);
        ui.painter().line(vec![a, b, c], Stroke::new(2.6 * grow, Color32::WHITE));
        ui.add_space(14.0);
        ui.label(RichText::new(t("You're all set")).font(style::semibold(24.0)));
        ui.add_space(4.0);
        ui.label(RichText::new(t("You can change all of this at any time in the settings")).size(15.0).color(pal().muted));
    });
    ui.add_space(20.0);
    let chord = crate::keys::kept("Ctrl+,");
    for (icon, what, place) in [
        (Icon::Settings, t("Layout, colours and preset"), tf("Settings ({}) > User Interface", &[chord])),
        (Icon::View3D, t("Orbit key"), tf("Settings ({}) > Graphics", &[chord])),
        (Icon::Search, t("Shortcuts"), t("Keyboard Shortcuts, and Find lists every tool with its keys").to_string()),
    ] {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
        let left = rect.left() + 38.0;
        icons::paint(ui.painter(), icon, Rect::from_center_size(pos2(left, rect.center().y), Vec2::splat(18.0)), pal().accent_ink);
        for (x, text) in [(24.0, RichText::new(what).font(style::semibold(13.5))), (214.0, RichText::new(place).color(pal().muted))] {
            let at = rect.with_min_x(left + x);
            ui.new_child(UiBuilder::new().max_rect(at).layout(Layout::left_to_right(Align::Center))).label(text);
        }
    }
}

/// The dots, one for each page, the one open drawn long; and Next.
fn foot(ui: &mut Ui, page: Page, act: &mut Option<Act>) {
    let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
    let bar = bar.shrink2(vec2(SIDE, 0.0));
    let n = Page::ALL.len();
    // The long one's room is kept wherever it is, so no dot moves but beside it.
    let (step, long) = (18.0, 16.0);
    let mut x = bar.center().x - (step * n as f32 + long) / 2.0;
    for (i, p) in Page::ALL.into_iter().enumerate() {
        let id = ui.scope_id().with(("welcome-dot", i));
        let open = ui.ctx().animate_bool_with_time(id, p == page, 0.2);
        let wide = step + long * open;
        let hit = Rect::from_min_size(pos2(x, bar.center().y - 12.0), vec2(wide, 24.0));
        x += wide;
        let r = ui.interact(hit, id, Sense::click());
        let label = tf("Page {} of {}: {}", &[&(i + 1).to_string(), &n.to_string(), t(p.name())]);
        r.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, p == page, &label));
        let ink = match (p == page, r.hovered()) {
            (true, _) => pal().accent,
            (false, true) => pal().muted,
            (false, false) => pal().border,
        };
        let dot = Rect::from_center_size(hit.center(), vec2(8.0 + long * open, 8.0));
        ui.painter().rect_filled(dot, 4.0, ink);
        if r.has_focus() {
            ui.painter().rect_stroke(hit, 6.0, style::focus_ring(), StrokeKind::Inside);
        }
        if r.on_hover_text(t(p.name())).clicked() && p != page {
            *act = Some(Act::Turn(p));
        }
    }
    let mut right = ui.new_child(UiBuilder::new().max_rect(bar).layout(Layout::right_to_left(Align::Center)));
    let (label, then) = page.next().map_or((t("Get started"), Act::Finish), |p| (t("Next"), Act::Turn(p)));
    let next = crate::popup::primary(label).min_size(vec2(108.0, 32.0));
    if right.add(next).clicked() {
        *act = Some(then);
    }
}

/// `n` cards of `size` in a row, centred, narrower where the dialog is.
fn cards(ui: &mut Ui, n: usize, size: Vec2, mut add: impl FnMut(&mut Ui, usize, Vec2)) {
    let (gap, room) = (12.0, ui.available_width());
    let wide = size.x.min((room - gap * (n as f32 - 1.0)) / n as f32).max(40.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        let used = wide * n as f32 + gap * (n as f32 - 1.0);
        ui.add_space(((room - used) / 2.0).max(0.0));
        for i in 0..n {
            add(ui, i, vec2(wide, size.y));
        }
    });
}

/// The ground of a choice, picked or not, and what says so to the keyboard and to a screen reader.
fn ground(ui: &mut Ui, size: Vec2, picked: bool, label: &str) -> (Rect, Response) {
    let (rect, r) = ui.allocate_exact_size(size, Sense::click());
    r.widget_info(|| WidgetInfo::selected(egui::Role::RadioButton, true, picked, label));
    let lit = ui.ctx().animate_bool_with_time(r.id.with("lit"), picked, 0.15);
    let fill = if picked {
        pal().select_fill
    } else if r.hovered() {
        pal().hover_fill
    } else {
        pal().surface
    };
    let edge = if picked { pal().accent } else { pal().border };
    ui.painter().rect(rect, 8.0, fill, Stroke::new(1.0 + lit, edge), StrokeKind::Inside);
    if r.has_focus() {
        ui.painter().rect_stroke(rect.expand(2.0), 9.0, style::focus_ring(), StrokeKind::Outside);
    }
    (rect, r)
}

/// A radio button's circle at `at`.
fn radio(p: &Painter, at: Pos2, picked: bool) {
    let ink = if picked { pal().accent } else { pal().muted };
    p.circle(at, 6.5, pal().surface, Stroke::new(1.5, ink));
    if picked {
        p.circle_filled(at, 3.5, ink);
    }
}

/// A choice as a card: its picture over its radio button and name, and a line about it.
fn card(ui: &mut Ui, size: Vec2, picked: bool, label: &str, about: Option<&str>, picture: impl FnOnce(&Painter, Rect)) -> Response {
    let (rect, r) = ground(ui, size, picked, label);
    let inner = rect.shrink(9.0);
    let tall = (inner.width() * 0.64).min(inner.height() - 26.0);
    let shot = Rect::from_min_size(inner.min, vec2(inner.width(), tall));
    let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    picture(&p, shot);
    let line = shot.bottom() + 16.0;
    radio(&p, pos2(inner.left() + 7.0, line), picked);
    let name = p.layout(label.to_string(), style::semibold(12.5), pal().text, inner.width() - 20.0);
    p.galley(pos2(inner.left() + 20.0, line - name.size().y / 2.0), name, pal().text);
    if let Some(about) = about {
        let text = p.layout(about.to_string(), FontId::proportional(12.0), pal().muted, inner.width());
        p.galley(pos2(inner.left(), line + 14.0), text, pal().muted);
    }
    r
}

/// A choice as a row: its radio button, its icon, its name, and what it is.
fn row(ui: &mut Ui, picked: bool, icon: Option<Icon>, label: &str, about: &str, tall: f32) -> Response {
    let (rect, r) = ground(ui, vec2(ui.available_width(), tall), picked, label);
    let p = ui.painter();
    radio(p, pos2(rect.left() + 20.0, rect.center().y), picked);
    let mut left = rect.left() + 40.0;
    if let Some(icon) = icon {
        icons::paint(p, icon, Rect::from_center_size(pos2(left + 13.0, rect.center().y), Vec2::splat(24.0)), pal().icon);
        left += 38.0;
    }
    let y = rect.center().y;
    p.text(pos2(left, y - 9.0), Align2::LEFT_CENTER, label, style::semibold(13.5), pal().text);
    let text = p.layout_no_wrap(about.to_string(), FontId::proportional(12.0), pal().muted);
    p.with_clip_rect(rect.shrink(4.0).intersect(ui.clip_rect())).galley(pos2(left, y + 9.0 - text.size().y / 2.0), text, pal().muted);
    r
}

/// The window small, in `profile`'s layout and `c`'s colours, with a plan on it: what a layout or a theme looks like.
fn window(p: &Painter, rect: Rect, profile: Profile, c: style::Palette, canvas_dark: bool) {
    let u = rect.width() / 100.0;
    let at = |x: f32, y: f32, w: f32, h: f32| Rect::from_min_size(rect.min + vec2(x, y) * u, vec2(w, h) * u);
    let tall = rect.height() / u;
    let ink = |c| crate::canvas::color_on(c, canvas_dark);
    p.rect_filled(rect, 4.0, ink(render::PAPER));
    p.rect_filled(at(0.0, 0.0, 100.0, 7.0), egui::CornerRadius { nw: 4, ne: 4, sw: 0, se: 0 }, c.app_bar);
    p.rect_filled(at(38.0, 2.6, 24.0, 1.8), 1.0, c.app_bar_muted);
    let pane = |r: Rect| {
        p.rect(r, 2.0, c.panel, Stroke::new(1.0, c.border), StrokeKind::Inside);
    };
    let bar = |x: f32, y: f32, w: f32, ink: Color32| {
        p.rect_filled(at(x, y, w, 1.8), 0.9, ink);
    };
    let list = |x: f32, y: f32, w: f32, n: usize, picked: usize| {
        for i in 0..n {
            let y = y + i as f32 * 4.6;
            if i == picked {
                p.rect_filled(at(x - 1.0, y - 1.2, w + 2.0, 4.2), 1.0, c.select_fill);
            }
            bar(x, y, w * if i % 2 == 0 { 0.9 } else { 0.65 }, if i == picked { c.accent } else { c.muted });
        }
    };
    let foot = tall - 2.0;
    // Where the plan stands: what the palettes leave.
    let free = match profile {
        Profile::BimCraft => {
            pane(at(2.0, 9.0, 19.0, foot - 9.0));
            for i in 0..8 {
                let y = 11.5 + i as f32 * 5.6;
                if y + 4.0 < foot {
                    p.rect_filled(at(3.5, y, 3.6, 3.6), 1.0, if i == 0 { c.accent } else { c.icon });
                }
            }
            list(9.5, 12.5, 9.5, ((foot - 13.0) / 4.6) as usize, 1);
            let half = 9.0 + (foot - 9.0) / 2.0;
            pane(at(77.0, 9.0, 21.0, half - 10.0));
            list(79.5, 12.5, 16.0, ((half - 14.0) / 4.6) as usize, 9);
            pane(at(77.0, half, 21.0, foot - half));
            list(79.5, half + 3.5, 16.0, ((foot - half - 4.0) / 4.6) as usize, 1);
            at(21.0, 7.0, 56.0, tall - 7.0)
        }
        Profile::Rev => {
            pane(at(2.0, 9.0, 96.0, 15.0));
            for i in 0..7 {
                bar(4.0 + i as f32 * 9.0, 11.0, 6.5, if i == 0 { c.accent } else { c.muted });
            }
            for i in 0..14 {
                p.rect_filled(at(4.5 + i as f32 * 6.5, 15.5, 4.2, 5.6), 1.0, if i == 0 { c.accent } else { c.control });
            }
            let half = 26.0 + (foot - 26.0) / 2.0;
            pane(at(2.0, 26.0, 21.0, half - 27.0));
            list(4.5, 29.0, 16.0, ((half - 29.0) / 4.6) as usize, 9);
            pane(at(2.0, half, 21.0, foot - half));
            list(4.5, half + 3.0, 16.0, ((foot - half - 3.0) / 4.6) as usize, 1);
            at(23.0, 24.0, 77.0, tall - 24.0)
        }
        Profile::Archicad => {
            pane(at(2.0, 9.0, 96.0, 16.0));
            for i in 0..8 {
                bar(4.0 + i as f32 * 7.0, 11.0, 4.8, c.text);
            }
            p.rect_filled(at(4.0, 15.0, 18.0, 8.0), 1.0, c.control);
            for i in 0..5 {
                bar(26.0 + i as f32 * 10.0, 18.0, 7.0, c.muted);
            }
            pane(at(2.0, 27.0, 13.0, foot - 27.0));
            for i in 0..((foot - 29.0) / 4.8) as usize {
                let y = 29.0 + i as f32 * 4.8;
                p.rect_filled(at(3.5, y, 3.2, 3.2), 1.0, if i == 0 { c.accent } else { c.icon });
                bar(8.0, y + 0.7, 5.0, c.muted);
            }
            pane(at(79.0, 27.0, 19.0, foot - 27.0));
            list(81.5, 30.0, 14.0, ((foot - 30.0) / 4.6) as usize, 2);
            at(15.0, 25.0, 64.0, tall - 25.0)
        }
    };
    // A small house in plan: its walls, one wall picked, a room's name.
    let size = vec2(free.width() * 0.62, free.height() * 0.62).min(vec2(f32::INFINITY, free.width() * 0.5));
    let r = Rect::from_center_size(free.center(), size);
    let wall = Stroke::new((1.6 * u).max(1.2), ink(render::Rgb(0, 0, 0)));
    let (mid, door) = (r.left() + r.width() * 0.58, r.height() * 0.28);
    for (a, b) in [
        (r.left_top(), r.right_top()),
        (r.left_top(), r.left_bottom()),
        (r.left_bottom(), r.right_bottom()),
        (pos2(mid, r.top()), pos2(mid, r.bottom() - door)),
    ] {
        p.line_segment([a, b], wall);
    }
    let picked = if canvas_dark { style::DARK.accent } else { style::LIGHT.accent };
    p.line_segment([r.right_top(), r.right_bottom()], Stroke::new(wall.width * 1.5, picked));
    let thin = Stroke::new(0.8, ink(render::Rgb(120, 120, 120)));
    p.line_segment([pos2(mid, r.bottom() - door), pos2(mid - door, r.bottom() - door)], thin);
    p.rect_stroke(rect, 4.0, Stroke::new(1.0, c.border), StrokeKind::Inside);
}

/// The logo in `rect`, `age` seconds into building itself: the tile, its grid drawn across, the walls up, the roof down onto them,
/// the door and the windows, and the level's mark. At `BUILD` it is `assets/app-icon/bimcraft.svg`.
fn house(p: &Painter, rect: Rect, age: f64) {
    const GREEN: Color32 = Color32::from_rgb(0x1F, 0x9D, 0x7F);
    const ORANGE: Color32 = Color32::from_rgb(0xF0, 0x7A, 0x3A);
    const CREAM: Color32 = Color32::from_rgb(0xF4, 0xEC, 0xD8);
    const INK: Color32 = Color32::from_rgb(0x17, 0x19, 0x1C);
    let k = rect.width() / 256.0;
    let at = |x: f32, y: f32| rect.min + vec2(x, y) * k;
    // The tile grows in.
    let tile = ease(age, 0.0, 0.4);
    let ground = Rect::from_center_size(rect.center(), Vec2::splat(240.0 * k * (0.8 + 0.2 * tile)));
    p.rect_filled(ground, 52.0 * k, GREEN.gamma_multiply(tile));
    // The grid, a line after another; short of the tile's round corners at its edges.
    for i in 0..10 {
        let c = 20.0 + 24.0 * i as f32;
        let long = ease(age, 0.2 + 0.03 * f64::from(i), 0.6 + 0.03 * f64::from(i));
        let away = (52.0 - (c - 8.0).min(248.0 - c)).max(0.0);
        let inset = 8.0 + 52.0 - (52.0f32 * 52.0 - away * away).sqrt();
        let end = inset + (256.0 - 2.0 * inset) * long;
        let line = Stroke::new(2.5 * k, Color32::from_white_alpha(82));
        if long > 0.0 {
            p.line_segment([at(c, inset), at(c, end)], line);
            p.line_segment([at(inset, c), at(end, c)], line);
        }
    }
    let shape = |points: &[(f32, f32)], fill: Color32, edge: f32, shown: f32| {
        if shown > 0.0 {
            let points: Vec<Pos2> = points.iter().map(|(x, y)| at(*x, *y)).collect();
            p.add(Shape::convex_polygon(points.clone(), fill.gamma_multiply(shown), Stroke::NONE));
            // Its corners round, as the logo's: egui's own are sharp, and spike where two sides nearly meet.
            let ink = INK.gamma_multiply(shown);
            for (i, a) in points.iter().enumerate() {
                p.line_segment([*a, points[(i + 1) % points.len()]], Stroke::new(edge * k, ink));
                p.circle_filled(*a, edge * k / 2.0, ink);
            }
        }
    };
    // The roof comes down from above, its far slope behind the walls.
    let roof = ease(age, 1.0, 1.5);
    let drop = -46.0 * (1.0 - roof);
    let down = |points: [(f32, f32); 4]| points.map(|(x, y)| (x, y + drop));
    shape(&down([(63.0, 71.3), (157.0, 125.6), (190.0, 137.0), (96.0, 82.7)]), ORANGE, 7.0, roof);
    // The walls rise from the ground: each top corner from the foot under it.
    let up = ease(age, 0.55, 1.05);
    let rise = |top: (f32, f32), foot: f32| (top.0, foot + (top.1 - foot) * up);
    if up > 0.0 {
        let gable = [(123.3, 228.7), (180.1, 195.9), rise((180.1, 132.4), 195.9), rise((151.7, 122.5), 212.3), rise((123.3, 165.2), 228.7)];
        shape(&gable, CREAM, 7.0, 1.0);
        shape(&[(39.9, 180.5), (123.3, 228.7), rise((123.3, 165.2), 228.7), rise((39.9, 117.1), 180.5)], CREAM, 7.0, 1.0);
    }
    shape(&down([(63.0, 71.3), (157.0, 125.6), (124.0, 175.1), (30.0, 120.8)]), ORANGE, 7.0, roof);
    // The door and the windows open from their middles.
    for (i, points) in [
        [(52.2, 187.7), (69.2, 197.5), (69.2, 159.2), (52.2, 149.3)],
        [(83.5, 187.1), (108.1, 201.3), (108.1, 181.6), (83.5, 167.4)],
        [(162.1, 187.7), (141.3, 199.7), (141.3, 180.0), (162.1, 167.9)],
    ]
    .into_iter()
    .enumerate()
    {
        let open = ease(age, 1.4 + 0.12 * i as f64, 1.75 + 0.12 * i as f64);
        let (cx, cy) = points.iter().fold((0.0, 0.0), |(x, y), q| (x + q.0 / 4.0, y + q.1 / 4.0));
        shape(&points.map(|(x, y)| (cx + (x - cx) * open, cy + (y - cy) * open)), GREEN, 6.0, open);
    }
    // The level's line is drawn, and its mark lands on it.
    let line = ease(age, 1.7, 2.0);
    if line > 0.0 {
        p.line_segment([at(138.0, 62.0), at(138.0 + 62.0 * line, 62.0)], Stroke::new(7.0 * k, INK));
    }
    let mark = ease(age, 1.9, 2.3);
    let y = -26.0 * (1.0 - mark);
    shape(&[(187.0, 37.0 + y), (213.0, 37.0 + y), (200.0, 59.0 + y)], ORANGE, 6.0, mark);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_a_mac_no_key_of_its_is_offered_and_every_system_can_have_none() {
        let elsewhere: Vec<OrbitModifier> = orbit_keys(false).into_iter().map(|(m, _)| m).collect();
        assert_eq!(elsewhere, [OrbitModifier::Off, OrbitModifier::Option, OrbitModifier::Control, OrbitModifier::Shift]);
        assert_eq!(orbit_keys(true).len(), OrbitModifier::ALL.len());
        assert_eq!(orbit_keys(true)[0].0, OrbitModifier::Off);
    }

    #[test]
    fn a_step_of_the_animation_starts_at_none_and_ends_whole() {
        assert_eq!((ease(0.0, 0.5, 1.0), ease(0.5, 0.5, 1.0), ease(1.0, 0.5, 1.0), ease(9.0, 0.5, 1.0)), (0.0, 0.0, 1.0, 1.0));
        assert!(ease(0.7, 0.5, 1.0) > 0.4, "quick first, then settling");
    }

    #[test]
    fn next_goes_through_every_page_and_ends() {
        let mut seen = vec![Page::Hello];
        while let Some(p) = seen.last().and_then(|p| p.next()) {
            seen.push(p);
        }
        assert_eq!(seen, Page::ALL);
    }
}
