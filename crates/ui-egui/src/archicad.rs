//! Archicad-style workspace. Menus and toolbox share the desktop's actions, options and palettes.

use super::*;

#[derive(Default)]
pub(crate) struct Workspace {
    pub entered: bool,
    pub marquee: bool,
    pub other_dock: Option<dock::Docking>,
    pub recent: [Option<Sheet>; 3],
}

impl BimApp {
    /// Keep a user's other palette arrangement intact when moving in and out of this workspace.
    pub(crate) fn change_profile(&mut self, next: style::Profile) {
        use style::Profile;
        if self.profile == next {
            return;
        }
        let entering = next == Profile::Archicad;
        if entering || self.profile == Profile::Archicad {
            let layout = self.ac.other_dock.take().unwrap_or_else(|| match next {
                Profile::Archicad => dock::Docking::archicad(),
                Profile::Rev => dock::Docking::revit(),
                Profile::BimCraft => dock::Docking::default(),
            });
            self.ac.other_dock = Some(std::mem::replace(&mut self.docking, layout));
            self.ac.marquee = false;
            self.follow_layout_shortcuts(entering);
        }
        self.profile = next;
    }

    pub(crate) fn ac_title(&mut self, ui: &mut Ui, view: &str) {
        ui.horizontal(|ui| {
            self.preset_chip(ui);
            let room = (ui.available_width() - 3.0 * titlebar::BUTTON_WIDTH).max(0.0);
            let caption = self.window_title(view);
            ui.add_sized(
                [room, 22.0],
                egui::Label::new(RichText::new(caption).color(pal().app_bar_text))
                    .truncate()
                    .halign(egui::Align::Min)
                    .sense(Sense::hover()),
            );
        });
    }

    pub(crate) fn ac_bars(&mut self, ui: &mut Ui) {
        let frame = style::card([true, true, true, false]).inner_margin(Margin::symmetric(5, 2));
        Panel::top("ac-bars").frame(frame).show_separator_line(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let menu = |label: &'static str| {
                    let heading = lang::tc("menu", label);
                    let text = if heading == label { t(label) } else { heading };
                    MenuButton::from_button(egui::Button::new(text).frame_when_inactive(false))
                };
                let ctx = ui.ctx().clone();
                menu("File").ui(ui, |ui| self.file_menu(ui, &ctx));
                for (title, tab) in [
                    (msg!("menu", "Edit"), Tab::Modify),
                    (msg!("View"), Tab::View),
                    (msg!("Design"), Tab::Architecture),
                    (msg!("menu", "Document"), Tab::Annotate),
                    (msg!("Options"), Tab::Manage),
                    (msg!("Collaborate"), Tab::Collaborate),
                ] {
                    if self.tab_shown(tab) {
                        menu(title).ui(ui, |ui| self.ac_menu(ui, tab));
                    }
                }
                menu("Window").ui(ui, |ui| {
                    self.palette_switches(ui);
                    ui.separator();
                    for sheet in self.views.clone() {
                        if ui.selectable_label(sheet == self.front, self.view_title(sheet)).clicked() {
                            self.open_sheet(sheet);
                            ui.close();
                        }
                    }
                });
                menu("Tools").ui(ui, |ui| {
                    if ui.button(t(if self.editing_tools { "Done" } else { "Edit Tools" })).clicked() {
                        self.edit_tools(!self.editing_tools);
                        ui.close();
                    }
                    if ui.button(t("Keyboard Shortcuts")).clicked() {
                        self.open_shortcuts();
                        ui.close();
                    }
                    for (tab, label, _) in TABS {
                        let menu =
                            matches!(tab, Tab::Modify | Tab::View | Tab::Architecture | Tab::Annotate | Tab::Manage | Tab::Collaborate);
                        if !menu && self.tab_shown(tab) {
                            SubMenuButton::new(t(label)).ui(ui, |ui| self.ac_menu(ui, tab));
                        }
                    }
                    for i in 0..self.plugin_tabs.len() {
                        let tab = Tab::Plugin(i);
                        if self.tab_shown(tab) {
                            SubMenuButton::new(self.tab_name(tab)).ui(ui, |ui| self.ac_menu(ui, tab));
                        }
                    }
                });
                menu(msg!("Help")).ui(ui, |ui| {
                    if ui.button(t("Keyboard Shortcuts")).clicked() {
                        self.open_shortcuts();
                        ui.close();
                    }
                    self.update_menu(ui);
                });
            });
            ui.separator();
            ScrollArea::horizontal().id_salt("ac-toolbar").auto_shrink([false, true]).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    let ctx = ui.ctx().clone();
                    let editing = self.editing_tools;
                    let button = |ui: &mut Ui, icon, key: &'static str| {
                        if !editing && ribbon::tool_hidden(key) {
                            return false;
                        }
                        let r = icon_button(ui, icon, key);
                        if editing {
                            let rect = r.rect;
                            edit_tool(ui, r, rect, key);
                            false
                        } else {
                            r.clicked()
                        }
                    };
                    if button(ui, Icon::Undo, "Undo") {
                        if self.sketch.is_some() {
                            self.unsketch()
                        } else {
                            self.run("undo", json!({}));
                        }
                    }
                    if button(ui, Icon::Redo, "Redo") {
                        self.run("redo", json!({}));
                    }
                    ui.separator();
                    if button(ui, Icon::Home, "Home") {
                        self.toggle_home();
                    }
                    if button(ui, Icon::Open, "Open") {
                        self.guard(Pending::Open, &ctx);
                    }
                    if button(ui, Icon::Save, "Save") {
                        self.save(&ctx, None);
                    }
                    ui.separator();
                    for (icon, label) in [
                        (Icon::Fit, "Zoom to Fit"),
                        (Icon::Measure, "Measure"),
                        (Icon::Align, "Align"),
                        (Icon::Move, "Move"),
                        (Icon::Copy, "Copy"),
                        (Icon::Rotate, "Rotate"),
                        (Icon::MirrorDraw, "Mirror Draw Axis"),
                        (Icon::Offset, "Offset"),
                        (Icon::Split, "Split"),
                        (Icon::Eyedropper, "Pick Up Parameters"),
                        (Icon::Syringe, "Inject Parameters"),
                    ] {
                        if button(ui, icon, label) {
                            if label == "Mirror Draw Axis" {
                                self.mirror_copy = false;
                            }
                            if label == "Rotate" {
                                self.rotate_copy = false;
                            }
                            self.execute_shortcut_action(label);
                        }
                    }
                    ui.separator();
                    if button(ui, Icon::Plan, "Floor Plan") {
                        self.ac_recall(0);
                    }
                    if button(ui, Icon::View3D, "3D View") {
                        self.open_sheet(Sheet::View3D);
                    }
                    if button(ui, Icon::Visibility, "Visibility/Graphics") {
                        self.open_graphics(0);
                    }
                    if button(ui, Icon::Settings, "Settings") {
                        self.settings_page = Some(settings::Page::Interface);
                    }
                    self.agents_toggle(ui);
                    ui.separator();
                    if icon_button(ui, Icon::Search, "Find").clicked() {
                        self.find = Some(String::new());
                    }
                });
            });
            ui.separator();
            ScrollArea::horizontal().id_salt("ac-info-scroll").auto_shrink([false, true]).show(ui, |ui| {
                ui.horizontal(|ui| {
                    let model = self.session.model.clone();
                    let scope = self.session.group_scope();
                    let held = bimcraft_core::groups::held(&model, &self.selection, scope.as_ref()).is_some();
                    let subject = self.subject();
                    // Use the same picker as Properties, including hosted families and group restrictions.
                    ui.allocate_ui_with_layout(vec2(225., 50.), egui::Layout::top_down(Align::Min), |ui| {
                        ui.shrink_clip_rect(ui.max_rect());
                        ui.add_enabled_ui(!held, |ui| self.type_selector(ui, &model, subject));
                    });
                    if self.type_subject().is_some() {
                        if icon_button(ui, Icon::TypeProperties, "Type Properties").clicked() {
                            self.edit_type();
                        }
                    } else if icon_button(ui, Icon::Properties, "Properties").clicked() {
                        self.toggle_properties();
                    }
                    ui.separator();
                    if let Some(target) = self.target() {
                        let shape = self.shape();
                        let geometry = icon_button(ui, draw::icon(shape), shape.label());
                        egui::Popup::menu(&geometry).show(|ui| {
                            ui.set_width(220.);
                            ribbon::rows(ui, |ui| self.draw_panel(ui, target));
                        });
                        ui.separator();
                    }
                    if (self.context().is_none() || self.table_on_screen()) && self.tool == Tool::Modify && self.note_edit.is_none() {
                        ui.label(t(if self.ac.marquee { msg!("Marquee") } else { msg!("Pointer") }));
                        ui.separator();
                        ui.label(self.view_title(self.sheet));
                    } else {
                        self.options(ui);
                    }
                });
            });
        });
    }

    fn ac_menu(&mut self, ui: &mut Ui, tab: Tab) {
        ui.set_width(245.0);
        ScrollArea::vertical().max_height(ui.ctx().content_rect().height() * 0.72).show(ui, |ui| {
            ribbon::rows(ui, |ui| self.tab_content(ui, tab));
        });
    }

    /// The common design tools in order, followed by the remaining disciplines.
    pub(crate) fn ac_tools(&mut self, ui: &mut Ui) {
        ScrollArea::vertical().id_salt("ac-toolbox").auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let edit = if self.editing_tools { "Done" } else { "Edit Tools" };
            if ui.button(t(edit)).clicked() {
                self.edit_tools(!self.editing_tools);
            }
            // The tabs are menus and groups here: Edit Tools lists them, each a box to tick.
            if self.editing_tools && group(ui, msg!("Tabs"), true) {
                let own = TABS.iter().map(|(tab, label, _)| (*tab, t(label).to_string()));
                let plugins = self.plugin_tabs.iter().enumerate().map(|(i, p)| (Tab::Plugin(i), self.plugin_tab_name(p)));
                for (tab, label) in own.chain(plugins).collect::<Vec<_>>() {
                    let mut on = !self.tab_taken_out(tab);
                    if ui.checkbox(&mut on, label).changed() {
                        self.toggle_tab(tab);
                    }
                }
            }
            if self.editing_tools || !ribbon::panel_hidden("tab:Architecture/Select") {
                ribbon::rows(ui, |ui| {
                    let arrow = self.tool == Tool::Modify;
                    if list_row(ui, Icon::Modify, "Pointer", arrow && !self.ac.marquee, "Select").clicked() {
                        self.set_tool(Tool::Modify);
                    }
                    if list_row(ui, Icon::Rectangle, "Marquee", self.ac.marquee, msg!("Drag a rectangle to select elements in the plan"))
                        .clicked()
                    {
                        self.set_tool(Tool::Modify);
                        self.ac.marquee = true;
                    }
                });
            }
            if self.sketch.is_some() {
                ribbon::rows(ui, |ui| self.tab_content(ui, Tab::Modify));
            }
            let design = [
                (Icon::Wall, "Wall", Tool::Wall(Vec::new())),
                (Icon::Column, "Column", Tool::Column),
                (Icon::Beam, "Beam", Tool::Run("beam", None)),
                (Icon::Floor, "Floor", Tool::Floor),
                (Icon::Roof, "Roof", Tool::Roof),
                (Icon::Stair, "Stair", Tool::Stair(Vec::new())),
                (Icon::Railing, "Railing", Tool::Railing(Vec::new())),
                (Icon::CurtainGridVertical, CURTAIN_TOOL, Tool::Wall(Vec::new())),
                (Icon::Door, "Door", Tool::Door),
                (Icon::Window, "Window", Tool::Window),
                (Icon::Shaft, "Shaft", Tool::Shaft(None)),
                (Icon::Room, "Room", Tool::Room),
                (Icon::Mass, "Mass", Tool::Mass(Vec::new())),
                (Icon::Component, "Component", Tool::Component),
                (Icon::Ceiling, "Ceiling", Tool::Ceiling),
                (Icon::Ramp, "Ramp", Tool::Ramp(Vec::new())),
            ];
            let views = [
                (Icon::Section, "Section", Tool::Section(None)),
                (Icon::Elevation, "Elevation", Tool::Elevation),
                (Icon::DetailView, "Callout", Tool::DetailView(None)),
                (Icon::Level, "Level", Tool::Level),
                (Icon::Grid, "Grid", Tool::Grid(None)),
            ];
            for (name, tools) in [(msg!("Design"), design.as_slice()), (msg!("Projection"), views.as_slice())] {
                if group(ui, name, true) {
                    ribbon::rows(ui, |ui| {
                        for (icon, label, tool) in tools {
                            // These rows are shortcuts to panels in other tabs. Respect their existing preset keys.
                            let panel = match *label {
                                "Beam" => "tab:Structure/Structure",
                                "Stair" | "Railing" | "Ramp" => "tab:Architecture/Circulation",
                                "Shaft" => "tab:Architecture/Opening",
                                "Room" => "tab:Architecture/Room & Area",
                                "Mass" => "tab:Massing/Conceptual Mass",
                                "Level" | "Grid" => "tab:Architecture/Datum",
                                "Section" | "Elevation" | "Callout" => "tab:View/Create",
                                _ => "tab:Architecture/Build",
                            };
                            let gone = self.tabs_hidden.iter().any(|tab| ribbon::tab_of(panel) == *tab) || ribbon::panel_hidden(panel);
                            if self.editing_tools || !gone {
                                self.model_tool(ui, *icon, label, label, tool);
                            }
                        }
                    });
                }
            }
            for (name, tab) in [
                (msg!("Document"), Tab::Annotate),
                ("Modify", Tab::Modify),
                ("Structure", Tab::Structure),
                ("Plumbing", Tab::Plumbing),
                ("Electrical", Tab::Electrical),
                ("Insert", Tab::Insert),
            ] {
                if self.tab_shown(tab) && group(ui, name, false) {
                    ui.push_id(tab_key(tab), |ui| ribbon::rows(ui, |ui| self.tab_content(ui, tab)));
                }
            }
        });
    }
}

fn group(ui: &mut Ui, label: &str, default: bool) -> bool {
    let id = ui.make_persistent_id(("ac-group", label));
    let mut open = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(default);
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::click());
    if r.clicked() {
        open = !open;
        ui.data_mut(|d| d.insert_temp(id, open));
    }
    let label = t(label);
    r.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, open, label));
    let p = ui.painter();
    p.rect_filled(rect, 0.0, if r.hovered() { pal().hover_fill } else { pal().control });
    if r.has_focus() {
        p.rect_stroke(rect, 0.0, style::focus_ring(), StrokeKind::Inside);
    }
    let at = rect.left_center() + vec2(9.0, 0.0);
    let dir = if open { vec2(0., 1.) } else { vec2(1., 0.) };
    let side = dir.rot90() * 4.0;
    p.add(egui::Shape::convex_polygon(vec![at - side - dir * 2., at + side - dir * 2., at + dir * 3.], pal().icon, Stroke::NONE));
    p.text(rect.left_center() + vec2(21., 0.), Align2::LEFT_CENTER, label, FontId::proportional(13.), pal().text);
    open
}

impl BimApp {
    pub(crate) fn ac_remember(&mut self, sheet: Sheet) {
        let slot = match sheet {
            Sheet::Plan(_) => 0,
            Sheet::Section(_) => 1,
            Sheet::Paper(_) => 2,
            _ => return,
        };
        self.ac.recent[slot] = Some(sheet);
    }

    /// The last plan, cut or layout is independent of the order of the tabs.
    pub(crate) fn ac_recall(&mut self, slot: usize) {
        let m = &self.session.model;
        let previous = self.ac.recent[slot].filter(|s| match *s {
            Sheet::Plan(k) => m.plan_level(k).is_some(),
            Sheet::Section(id) => m.section_geometry(id).is_some(),
            Sheet::Paper(id) => m.sheet(id).is_some(),
            _ => false,
        });
        let sheet = previous.or_else(|| match slot {
            0 => m.levels().first().map(|(id, _)| Sheet::Plan(m.primary_plan(*id, false).unwrap_or(*id))),
            1 => (m.rare("section").into_iter().find(|id| m.section(*id).is_some()))
                .or_else(|| m.rare("elevation").into_iter().next())
                .map(Sheet::Section),
            _ => m.rare("sheet").into_iter().next().map(Sheet::Paper),
        });
        if let Some(sheet) = sheet {
            self.open_sheet(sheet);
        } else {
            let message = match slot {
                0 => msg!("This project has no levels. Add one with the Level tool."),
                1 => msg!("Create a section or elevation first."),
                _ => msg!("Create a sheet first."),
            };
            self.status = Status { text: t(message).into(), error: false, folders: Vec::new() };
        }
    }

    pub(crate) fn ac_story(&mut self, up: bool) {
        let m = &self.session.model;
        let current = self.plan_level().or_else(|| match self.ac.recent[0] {
            Some(Sheet::Plan(k)) => m.plan_level(k),
            _ => None,
        });
        let levels = m.levels();
        let Some(i) = levels.iter().position(|(id, _)| Some(*id) == current) else {
            self.ac_recall(0);
            return;
        };
        if let Some((id, _)) = levels.get(if up { i + 1 } else { i.saturating_sub(1) })
            && Some(*id) != current
        {
            self.open_sheet(Sheet::Plan(m.primary_plan(*id, false).unwrap_or(*id)));
        }
    }

    pub(crate) fn ac_projection(&mut self, perspective: bool) {
        self.open_3d(None);
        let m = &self.session.model;
        let on = m.default_3d().and_then(|id| m.elements.get(id)).is_some_and(|e| matches!(e,Element::View3D(v) if v.lens().is_some()));
        if on != perspective {
            self.run("perspective", json!({"on":perspective}));
        }
    }
}

/// How wide `name`'s tab is.
pub(crate) fn tab_width(ui: &Ui, name: &str) -> f32 {
    (ui.painter().layout_no_wrap(name.into(), FontId::proportional(13.), pal().text).size().x + 62.).clamp(148., 300.)
}

pub(crate) fn tab(ui: &mut Ui, sheet: Sheet, name: &str, active: bool, sense: Sense, many: bool, tint: Option<[u8; 3]>) -> Response {
    let icon = match sheet {
        Sheet::Plan(_) => Icon::Plan,
        Sheet::Ceiling(_) => Icon::Ceiling,
        Sheet::Section(_) => Icon::Section,
        Sheet::Drafting(_) => Icon::DraftingView,
        Sheet::View3D => Icon::View3D,
        Sheet::Paper(_) => Icon::Sheet,
        Sheet::Schedule(_) | Sheet::Table(_) => Icon::Schedule,
        Sheet::Family(..) => Icon::FamilyEditor,
    };
    let font = FontId::proportional(13.);
    let (rect, r) = ui.allocate_exact_size(vec2(tab_width(ui, name), 26.), sense);
    r.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, active, name));
    let p = ui.painter();
    // Colorized tabs tint it as they do the pills of the other layouts.
    let tinted = crate::tabcolors::tint_choice(tint, active, r.hovered());
    let own = if active {
        pal().surface
    } else if r.hovered() {
        pal().hover_fill
    } else {
        pal().control
    };
    let (fill, ink) = tinted.map_or((own, pal().text), |(fill, _, ink)| (fill, ink));
    p.rect_filled(rect, 0., fill);
    p.vline(rect.right(), rect.y_range(), Stroke::new(1., pal().border));
    icons::paint(p, icon, Rect::from_center_size(rect.left_center() + vec2(14., 0.), vec2(18., 18.)), pal().icon);
    let clip = rect.with_max_x(rect.right() - if many { 28. } else { 4. });
    p.with_clip_rect(clip.intersect(ui.clip_rect())).text(rect.left_center() + vec2(28., 0.), Align2::LEFT_CENTER, name, font, ink);
    if r.has_focus() {
        p.rect_stroke(rect, 0., style::focus_ring(), StrokeKind::Inside);
    }
    r.on_hover_text(name)
}
