//! The right-click menu every view has (plans, ceiling plans, sections, elevations, the 3D view,
//! sheets and schedules), as Revit's: what the open view and the selection can do. A menu is groups
//! of [`Item`]s, drawn with separators between them; [`BimApp::context_items`] says which items the
//! moment offers, and [`BimApp::act`] does what one says. A new item is an [`Action`] variant, its
//! label (a row in `lang::WORDS`), the group it joins in `context_items`, and its arm in `act`.

use bimcraft_i18n::msg;
use serde_json::json;

use egui::{Button, Response, Ui};

use crate::lang::{t, tf};
use crate::{BimApp, Sheet, Tool};

/// The two scopes offered wherever a type can select its instances.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum InstanceScope {
    View,
    Project,
}

/// Shared submenu for canvas selections and Project Browser types. `shortcut` shows SA beside Visible in View: the key acts on
/// the canvas's selection, so a browser type's menu leaves it out.
pub(crate) fn instances_menu(ui: &mut egui::Ui, enabled: bool, shortcut: bool) -> Option<InstanceScope> {
    let mut chosen = None;
    ui.add_enabled_ui(enabled, |ui| {
        ui.menu_button(t(msg!("Select All Instances")), |ui| {
            for (scope, label) in [(InstanceScope::View, msg!("Visible in View")), (InstanceScope::Project, msg!("In Entire Project"))] {
                let mut button = Button::new(t(label));
                if shortcut && scope == InstanceScope::View {
                    button = button.shortcut_text("SA");
                }
                if ui.add(button).clicked() {
                    chosen = Some(scope);
                    ui.close();
                }
            }
        });
    });
    chosen
}

/// What an item of the menu does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    /// Esc: the tool's points, else the tool, else the selection.
    Cancel,
    /// Enter: a spline or a polyline made of the points clicked so far.
    Finish,
    /// Enter: the detail lines selected are a custom fill pattern's (Fill Patterns' New Pattern > Custom).
    FinishPick,
    /// O: the next click sets the local origin the next point is typed from.
    SnapFrom,
    /// Which point of the element being placed lands where it is placed: its start, centre or end.
    Anchor(crate::canvas::Anchor),
    ZoomToFit,
    ZoomIn,
    ZoomOut,
    /// The 3D view's default orientation.
    HomeView,
    /// The Family Editor on the family of what is selected.
    EditFamily,
    EditType,
    /// Tags moved by hand, back where their types put them.
    PutTagBack,
    /// Another number for a keynote tag.
    ChangeKeynote,
    /// Edit Slopes on the ceiling selected.
    EditSlopes,
    /// The rooms the tags selected name, selected instead: a room with a tag has no label of its own to click.
    SelectRoom,
    /// The framing systems the beams and the framing members selected are in, selected instead: a system has nothing of its own
    /// to click but its members.
    SelectFramingSystem,
    /// Tags' leaders bent, straight again.
    StraightenLeader,
    /// Tags' leaders ended elsewhere, on what they name again.
    ReattachLeader,
    PickNewHost,
    SelectAllInstances,
    SelectInstances(InstanceScope),
    HideElement,
    HideCategory,
    /// What of the selection the view hides, picked while Reveal Hidden Elements draws it: shown in the view again.
    UnhideElement,
    UnhideCategory,
    /// Override: the item that opens the list of the two below.
    Override,
    /// Layers of its own for the element selected, from a phase on.
    OverrideLayers,
    OverrideGraphics,
    /// How the view draws the element selected, kept; and given to those selected, in this view or another.
    CopyOverrides,
    PasteOverrides,
    /// The view on screen's overrides of its elements, kept; and given to it from the view copied.
    CopyViewOverrides,
    PasteViewOverrides,
    CreateGroup,
    Ungroup,
    /// The group selected in Edit Group.
    EditGroup,
    /// The sides of the dormer cut selected, picked again.
    EditDormerCut,
    /// Align Material: a face of the selection, and where its picture and pattern start on it.
    AlignMaterial,
    /// The members selected excluded from their groups, or every excluded member of the groups selected back.
    ExcludeMember,
    RestoreExcluded,
    Delete,
    /// The pictures selected shown whole again.
    ResetCrop,
    /// The linked CAD drawings selected, read again from their files.
    ReloadCad,
    /// The camera selected in a plan: open its 3D view.
    OpenView,
    /// The view selected on a sheet: edited there, or opened in a tab of its own; and the one being edited there finished.
    EditOnSheet,
    OpenPlaced,
    FinishView,
    FinishSchedule,
    /// The 3D view's Work Plane dialog.
    WorkPlane,
    /// The selected walls' and runs' joins refused (Revit's Disallow Join), or taken up again.
    DisallowJoin,
    AllowJoin,
    RemoveContourLabels,
    /// The selected elements pinned where they are, or unpinned.
    Pin,
    Unpin,
    /// Revit's Arrange: the selected detail elements up or down their view's draw order (`arrange`). To the front and to the
    /// back also for pictures: drawn over their view's lines, or under them.
    BringToFront,
    BringForward,
    SendToBack,
    SendBackward,
    /// Edit Dimension References: the selected dimension's references picked again.
    EditDimensionReferences,
    /// The dimensions selected made one string.
    MergeDimensions,
    /// Delete Witness Line, on a witness line's grip: what it measures to taken out of the selected dimension.
    DeleteWitnessLine,
    /// Of a curtain wall's mullion picked: every mullion along its grid.
    SelectAlongGrid,
    /// Of a run of trusses: the one under the pointer by itself, a run on each side; and a run for each of their shapes (`truss_split`).
    SplitTruss,
    SplitTrussShapes,
    /// Change Base Level: the selection put on a level where it stands (`change_level`). `None` is the item that opens the
    /// list of levels; `Some` the level picked from it.
    ChangeLevel(Option<bimcraft_core::model::Id>),
    /// Show Level Head: the selected levels' heads in this section or elevation (`levelheads.rs`). `None` is the item that
    /// opens the list.
    LevelHeads(Option<crate::levelheads::Heads>),
    AddJog,
    RemoveJog,
    /// One more post where the selected railing was right clicked (`railing_part`'s `add`).
    AddRailingPost,
    /// The selection to the clipboard, taken away or kept; and the clipboard pasted by hand (`clipboard.rs`).
    Cut,
    CopyToClipboard,
    Paste,
    /// Repeat: the last tool started again (Enter in Modify does the same).
    Repeat,
    /// Recent Commands: `None` is the item that opens the list of the tools started last; `Some` the one picked from it.
    Recent(Option<u8>),
    /// Dimension Stair: the selected stair's dimensions placed in the view shown.
    DimensionStair,
}

impl Action {
    /// Its label, in English: the menu translates it.
    pub(crate) fn label(self) -> &'static str {
        match self {
            Action::Cancel => "Cancel",
            Action::Finish => msg!("Finish Drawing"),
            Action::FinishPick => "Finish",
            Action::SnapFrom => msg!("Snap From"),
            Action::Anchor(crate::canvas::Anchor::Start) => msg!("Place by Start"),
            Action::Anchor(crate::canvas::Anchor::Centre) => msg!("Place by Centre"),
            Action::Anchor(crate::canvas::Anchor::End) => msg!("Place by End"),
            Action::ZoomToFit => "Zoom to Fit",
            Action::ZoomIn => "Zoom In",
            Action::ZoomOut => "Zoom Out",
            Action::HomeView => "Home View",
            Action::EditFamily => "Edit Family",
            Action::EditType => "Edit Type",
            Action::PutTagBack => msg!("Put Tag Back"),
            Action::ChangeKeynote => msg!("Change Keynote…"),
            Action::EditSlopes => msg!("Edit Slopes"),
            Action::SelectRoom => msg!("Select Room"),
            Action::SelectFramingSystem => msg!("Select Framing System"),
            Action::StraightenLeader => msg!("Straighten Leader"),
            Action::ReattachLeader => msg!("Reattach Leader"),
            Action::PickNewHost => msg!("Pick New Host"),
            Action::DimensionStair => msg!("Dimension Stair"),
            Action::SelectAllInstances => msg!("Select All Instances"),
            Action::SelectInstances(InstanceScope::View) => msg!("Visible in View"),
            Action::SelectInstances(InstanceScope::Project) => msg!("In Entire Project"),
            Action::HideElement => "Hide Element",
            Action::HideCategory => "Hide Category",
            Action::UnhideElement => "Unhide Element",
            Action::UnhideCategory => "Unhide Category",
            Action::Override => msg!("Override"),
            Action::OverrideLayers => msg!("Override Instance Layers"),
            Action::OverrideGraphics => "Override Graphics",
            Action::CopyOverrides => msg!("Copy Graphic Overrides"),
            Action::PasteOverrides => msg!("Paste Graphic Overrides"),
            Action::CopyViewOverrides => crate::overrides::COPY_VIEW,
            Action::PasteViewOverrides => crate::overrides::PASTE_VIEW,
            Action::CreateGroup => msg!("Create Group"),
            Action::Ungroup => msg!("Ungroup"),
            Action::EditGroup => msg!("Edit Group"),
            Action::EditDormerCut => msg!("Edit Dormer Cut"),
            Action::AlignMaterial => crate::align_material::TOOL,
            Action::ExcludeMember => msg!("Exclude"),
            Action::RestoreExcluded => msg!("Restore All Excluded"),
            Action::Delete => "Delete",
            Action::ResetCrop => msg!("Reset Crop"),
            Action::ReloadCad => msg!("Reload CAD"),
            Action::OpenView => msg!("Open Camera View"),
            Action::EditOnSheet => msg!("Edit View on Sheet"),
            Action::OpenPlaced => msg!("Open View in Its Own Tab"),
            Action::FinishView => msg!("Finish Editing View"),
            Action::FinishSchedule => msg!("Finish Editing Schedule"),
            Action::WorkPlane => msg!("Set Work Plane…"),
            Action::DisallowJoin => msg!("Disallow Join"),
            Action::AllowJoin => msg!("Allow Join"),
            Action::RemoveContourLabels => msg!("Remove Contour Labels"),
            Action::Pin => msg!("Pin"),
            Action::Unpin => msg!("Unpin"),
            Action::BringToFront => msg!("Bring to Front"),
            Action::BringForward => msg!("Bring Forward"),
            Action::SendToBack => msg!("Send to Back"),
            Action::SendBackward => msg!("Send Backward"),
            Action::EditDimensionReferences => msg!("Edit Dimension References"),
            Action::MergeDimensions => msg!("Merge Dimension Strings"),
            Action::DeleteWitnessLine => msg!("Delete Witness Line"),
            Action::SelectAlongGrid => msg!("Select Along Grid"),
            Action::SplitTruss => msg!("Split Off This Truss"),
            Action::SplitTrussShapes => msg!("Split Where the Shape Changes"),
            Action::Cut => msg!("Cut to Clipboard"),
            Action::CopyToClipboard => msg!("Copy to Clipboard"),
            Action::Paste => msg!("Paste"),
            Action::ChangeLevel(_) => msg!("Change Base Level"),
            Action::Repeat => msg!("Repeat"),
            Action::Recent(_) => msg!("Recent Commands"),
            Action::LevelHeads(_) => msg!("Show Level Head"),
            Action::AddJog => msg!("Add Jog"),
            Action::RemoveJog => msg!("Remove Jog"),
            Action::AddRailingPost => msg!("Add Post Here"),
        }
    }

    /// The keys that do the same, shown beside it.
    pub(crate) fn shortcut(self) -> Option<&'static str> {
        match self {
            Action::Cancel => Some("Esc"),
            Action::Finish | Action::FinishPick => Some("Enter"),
            Action::SnapFrom => Some("O"),
            Action::ZoomToFit => Some("ZF"),
            Action::SelectAllInstances | Action::SelectInstances(InstanceScope::View) => Some("SA"),
            Action::HideElement => Some("EH"),
            Action::HideCategory => Some("VH"),
            Action::UnhideElement => Some("EU"),
            Action::UnhideCategory => Some("VU"),
            Action::OverrideGraphics => Some("EO"),
            Action::CreateGroup => Some("GP"),
            Action::Ungroup => Some("UG"),
            Action::EditGroup => Some("GE"),
            Action::ExcludeMember => Some("EM"),
            Action::RestoreExcluded => Some("RA"),
            Action::Delete => Some("Del"),
            Action::Pin => Some("PN"),
            Action::Unpin => Some("UP"),
            Action::Cut => Some(crate::keys::kept("Ctrl+X")),
            Action::CopyToClipboard => Some(crate::keys::kept("Ctrl+C")),
            Action::Paste => Some(crate::keys::kept("Ctrl+V")),
            Action::Repeat => Some("Enter"),
            _ => None,
        }
    }
}

/// An item of the menu: what it does, whether it can now, and whether it is the choice in force (a tick beside it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Item {
    pub action: Action,
    pub enabled: bool,
    pub on: bool,
}

impl Item {
    fn new(action: Action, enabled: bool) -> Item {
        Item { action, enabled, on: false }
    }
}

/// The levels Change Base Level offers: each level's id, what the list says of it, and whether the selection is on it.
pub(crate) type Levels = Vec<(bimcraft_core::model::Id, String, bool)>;

/// What the menu's lists say: Change Base Level's levels, and the names of the tools Repeat and Recent Commands start,
/// newest first, translated.
#[derive(Default)]
pub(crate) struct Lists {
    pub levels: Levels,
    pub recent: Vec<String>,
    /// Why Override Instance Layers can't be chosen, if it can't.
    pub no_layers: Option<String>,
    /// Whether the view on screen has graphics to override.
    pub graphics: bool,
    /// Whether one element is selected whose overrides there can be copied, and whether some are held to paste on the selection.
    pub copy_overrides: bool,
    pub paste_overrides: bool,
}

/// The menu of `groups` on `response`'s right click; the item clicked goes to `chosen`. Free of the
/// app, so a view drawing in a closure that holds it can still offer the menu. `lists` are what its submenus offer.
pub(crate) fn menu(response: &Response, groups: &[Vec<Item>], lists: &Lists, chosen: &mut Option<Action>) {
    response.context_menu(|ui| menu_body(ui, groups, lists, chosen));
}

/// What the menu holds: for one that offers more besides.
pub(crate) fn menu_body(ui: &mut Ui, groups: &[Vec<Item>], lists: &Lists, chosen: &mut Option<Action>) {
    let levels = &lists.levels;
    for (i, group) in groups.iter().filter(|g| !g.is_empty()).enumerate() {
        if i > 0 {
            ui.separator();
        }
        for item in group {
            if item.action == Action::SelectAllInstances {
                if let Some(scope) = instances_menu(ui, item.enabled, true) {
                    *chosen = Some(Action::SelectInstances(scope));
                }
                continue;
            }
            if item.action == Action::Repeat {
                let Some(name) = lists.recent.first() else { continue };
                if ui.button(tf("Repeat [{}]", &[name])).clicked() {
                    *chosen = Some(Action::Repeat);
                    ui.close();
                }
                continue;
            }
            if item.action == Action::Recent(None) {
                ui.menu_button(t(item.action.label()), |ui| {
                    for (i, name) in lists.recent.iter().enumerate() {
                        if ui.button(name.as_str()).clicked() {
                            *chosen = Some(Action::Recent(u8::try_from(i).ok()));
                            ui.close();
                        }
                    }
                });
                continue;
            }
            if item.action == Action::ChangeLevel(None) {
                ui.add_enabled_ui(item.enabled, |ui| {
                    ui.menu_button(t(item.action.label()), |ui| {
                        for (id, name, on) in levels {
                            // The level it is on already is said, and changes nothing.
                            if ui.add_enabled(!on, Button::new(name.as_str()).selected(*on)).clicked() {
                                *chosen = Some(Action::ChangeLevel(Some(*id)));
                                ui.close();
                            }
                        }
                    });
                });
                continue;
            }
            if item.action == Action::Override {
                ui.menu_button(t(item.action.label()), |ui| {
                    let layers = ui.add_enabled(lists.no_layers.is_none(), Button::new(t(Action::OverrideLayers.label())));
                    let layers = match &lists.no_layers {
                        Some(why) => layers.on_disabled_hover_text(why.as_str()),
                        None => {
                            layers.on_hover_text(t("Gives this element its own layers from a chosen phase on. Its type isn't changed."))
                        }
                    };
                    if layers.clicked() {
                        *chosen = Some(Action::OverrideLayers);
                        ui.close();
                    }
                    let keys = crate::shortcuts::hint_for_label("Override Graphics by Element");
                    let keys =
                        if keys.is_empty() { Action::OverrideGraphics.shortcut().unwrap_or_default().into() } else { keys.join(", ") };
                    let graphics = Button::new(t(Action::OverrideGraphics.label())).shortcut_text(keys);
                    if ui.add_enabled(lists.graphics, graphics).clicked() {
                        *chosen = Some(Action::OverrideGraphics);
                        ui.close();
                    }
                    ui.separator();
                    let copy = ui.add_enabled(lists.copy_overrides, Button::new(t(Action::CopyOverrides.label())));
                    if copy
                        .on_hover_text(t(msg!("Keeps how this view draws this element, to paste on others here or in another view")))
                        .on_disabled_hover_text(t(msg!("Select one element this view draws")))
                        .clicked()
                    {
                        *chosen = Some(Action::CopyOverrides);
                        ui.close();
                    }
                    let paste = ui.add_enabled(lists.paste_overrides, Button::new(t(Action::PasteOverrides.label())));
                    if paste
                        .on_hover_text(t(msg!("Draws the selected elements as the one copied from, in this view")))
                        .on_disabled_hover_text(t(msg!("Copy an element's graphic overrides first")))
                        .clicked()
                    {
                        *chosen = Some(Action::PasteOverrides);
                        ui.close();
                    }
                });
                continue;
            }
            if item.action == Action::LevelHeads(None) {
                ui.menu_button(t(item.action.label()), |ui| {
                    for heads in crate::levelheads::Heads::ALL {
                        if ui.button(heads.label()).clicked() {
                            *chosen = Some(Action::LevelHeads(Some(heads)));
                            ui.close();
                        }
                    }
                });
                continue;
            }
            let mut button = Button::new(t(item.action.label())).selected(item.on);
            let live = crate::shortcuts::hint_for_label(item.action.label());
            if !live.is_empty() {
                button = button.shortcut_text(live.join(", "));
            } else if let Some(keys) = item.action.shortcut() {
                button = button.shortcut_text(keys);
            }
            let mut r = ui.add_enabled(item.enabled, button);
            if item.action == Action::SplitTrussShapes {
                r = r.on_disabled_hover_text(t("Every truss in this row has the same shape"));
            }
            if r.clicked() {
                *chosen = Some(item.action);
                ui.close();
            }
        }
    }
}

impl BimApp {
    /// What the menu offers now, in groups: cancelling; what the selection can do; what the view
    /// can (zooming, but not in a schedule).
    pub(crate) fn context_items(&self) -> Vec<Vec<Item>> {
        let some = !self.selection.is_empty();
        let section_box = self.section_box_selected().is_some();
        let mut first = vec![Item::new(Action::Cancel, some || section_box || self.tool != Tool::Modify)];
        if self.finishable() {
            first.insert(0, Item::new(Action::Finish, true));
        }
        if self.picking_pattern_lines() {
            first.insert(0, Item::new(Action::FinishPick, true));
        }
        // Repeat and Recent Commands, once a placing tool has been used, outside a sketch.
        if !self.recent_tools.is_empty() && self.sketch.is_none() {
            first.extend([Item::new(Action::Repeat, true), Item::new(Action::Recent(None), true)]);
        }
        let mut groups = vec![first];
        // A view edited on its sheet: back to the sheet.
        if self.through.is_some() {
            let finish = if matches!(self.sheet, Sheet::Table(_)) { Action::FinishSchedule } else { Action::FinishView };
            groups.push(vec![Item::new(finish, self.can_finish_view())]);
        }
        if let (Sheet::Paper(_), [viewport]) = (self.sheet, self.selection.as_slice())
            && self.placed_view(*viewport).is_some()
        {
            groups.push(vec![Item::new(Action::EditOnSheet, self.edits_on_sheet(*viewport)), Item::new(Action::OpenPlaced, true)]);
        }
        // The section box selected: what of it the view can change is whether it is seen, and how.
        if section_box {
            groups.push(vec![
                Item::new(Action::HideElement, true),
                Item::new(Action::HideCategory, true),
                Item::new(Action::OverrideGraphics, true),
            ]);
        }
        if some {
            let m = &self.session.model;
            // A camera picked in a plan: open its 3D view, or delete it.
            let camera =
                matches!(self.selection.as_slice(), [id] if matches!(m.elements.get(id), Some(bimcraft_core::model::Element::View3D(_))));
            if self.curtain_mullion_picked() {
                groups.push(vec![Item::new(Action::SelectAlongGrid, true)]);
            }
            if camera {
                groups.push(vec![Item::new(Action::OpenView, true), Item::new(Action::Delete, true)]);
            } else {
                // A family instance selected: its family, as Revit offers it.
                let family = self.selection.iter().any(|id| m.elements.get(id).is_some_and(|e| e.family().is_some()))
                    || self.family_in_hand().is_some();
                let mut edits = Vec::new();
                if self.rehost_selected() {
                    edits.push(Item::new(Action::PickNewHost, self.rehost_available()));
                }
                if self.dormer_cut_in_hand().is_some() {
                    edits.push(Item::new(Action::EditDormerCut, true));
                }
                if self.can_align_material() && self.tool == Tool::Modify && self.sketch.is_none() {
                    edits.push(Item::new(Action::AlignMaterial, true));
                }
                if family {
                    edits.push(Item::new(Action::EditFamily, self.family_in_hand().is_some()));
                }
                // One stair, in a view its dimensions can stand in.
                if self.stair_to_dimension().is_some() {
                    edits.push(Item::new(Action::DimensionStair, true));
                }
                edits.extend([
                    Item::new(Action::EditType, self.can_edit_type()),
                    Item::new(
                        Action::SelectAllInstances,
                        self.selection
                            .iter()
                            .filter_map(|id| m.elements.get(*id))
                            .any(|e| bimcraft_core::selection::instance_type(e).is_some()),
                    ),
                    Item::new(Action::Delete, true),
                ]);
                if self.selected_ceiling().is_some() && !matches!(self.tool, Tool::CeilingSlopes(_)) {
                    edits.insert(0, Item::new(Action::EditSlopes, self.can_edit_slopes()));
                }
                if let Some((here, shapes)) = self.trusses_to_split() {
                    edits.insert(0, Item::new(Action::SplitTrussShapes, shapes));
                    edits.insert(0, Item::new(Action::SplitTruss, here));
                }
                if self.keynote_selected().is_some() {
                    edits.insert(0, Item::new(Action::ChangeKeynote, true));
                }
                if !self.moved_tags().is_empty() {
                    edits.push(Item::new(Action::PutTagBack, true));
                }
                if !self.tagged_rooms(&self.selection).is_empty() {
                    edits.push(Item::new(Action::SelectRoom, true));
                }
                if self.selection.iter().any(|id| bimcraft_core::framing::beams::system_of(m, *id).is_some()) {
                    edits.insert(0, Item::new(Action::SelectFramingSystem, true));
                }
                for (action, field) in [(Action::StraightenLeader, "leader_bend"), (Action::ReattachLeader, "leader_end")] {
                    if !self.led_tags(field).is_empty() {
                        edits.push(Item::new(action, true));
                    }
                }
                groups.push(edits);
                // What is pinned stays where it is until it is unpinned.
                let pinned: Vec<bool> = self.selection.iter().map(|id| m.is_pinned(*id)).collect();
                groups.push(vec![Item::new(Action::Pin, pinned.iter().any(|p| !*p)), Item::new(Action::Unpin, pinned.iter().any(|p| *p))]);
                // Detail elements of one view go up and down its draw order.
                if self.arrangeable() {
                    groups.push(vec![
                        Item::new(Action::BringToFront, true),
                        Item::new(Action::BringForward, true),
                        Item::new(Action::SendToBack, true),
                        Item::new(Action::SendBackward, true),
                    ]);
                }
                // A selection of one kind groups; a group comes apart, is edited, or gets its excluded members back; a member
                // Tab picked is excluded.
                // A mixed selection groups too: Create Group asks which kind to make of it.
                let groupable = self.groupable().is_some() || {
                    let split = bimcraft_core::groups::split(&self.session.model, &self.selection);
                    !split.model.is_empty() || !split.detail.is_empty()
                };
                let (grouped, members) = (self.groups_selected(), self.members_selected());
                if groupable || !grouped.is_empty() || !members.is_empty() {
                    let mut items = vec![Item::new(Action::CreateGroup, groupable), Item::new(Action::Ungroup, !grouped.is_empty())];
                    if !grouped.is_empty() {
                        items.push(Item::new(Action::EditGroup, grouped.len() == 1 && self.editing_group().is_none()));
                        items.push(Item::new(Action::RestoreExcluded, !self.groups_excluding().is_empty()));
                    }
                    if !members.is_empty() {
                        items.push(Item::new(Action::ExcludeMember, true));
                    }
                    groups.push(items);
                }
            }
            // Walls and runs mitre against what they meet; any of them may refuse (Revit's Disallow
            // Join). Each item is offered when some selected element would change by taking it.
            let joins: Vec<bool> = self
                .selection
                .iter()
                .filter_map(|id| match m.elements.get(*id) {
                    Some(bimcraft_core::model::Element::Wall(w)) => Some(w.join),
                    Some(e) => e.run().map(|r| r.join),
                    _ => None,
                })
                .collect();
            let front: Vec<bool> = self.pictures_selected().map(|(_, im)| im.front).collect();
            if !front.is_empty() {
                let mut items =
                    vec![Item::new(Action::BringToFront, front.contains(&false)), Item::new(Action::SendToBack, front.contains(&true))];
                if self.pictures_selected().any(|(_, im)| im.crop.is_some()) {
                    items.push(Item::new(Action::ResetCrop, true));
                }
                groups.push(items);
            }
            if !self.linked_cads().is_empty() {
                groups.push(vec![Item::new(Action::ReloadCad, true)]);
            }
            // What the view on screen hides and paints.
            if self.graphic_view().is_some() && !camera {
                groups.push(vec![
                    Item::new(Action::HideElement, true),
                    Item::new(Action::HideCategory, true),
                    Item::new(Action::Override, true),
                ]);
            } else if self.instance_layers_subject().is_ok() {
                // A schedule's row: no graphics there, but its element may still take layers of its own.
                groups.push(vec![Item::new(Action::Override, true)]);
            }
            // What stands on a level may go on another, where it is.
            if bimcraft_core::relevel::can_change_level(m, &self.selection) {
                groups.push(vec![Item::new(Action::ChangeLevel(None), true)]);
            }
            if self.railing_post_at.is_some_and(|(id, _)| self.selection == [id]) {
                groups.push(vec![Item::new(Action::AddRailingPost, true)]);
            }
            // Levels in a section or an elevation: their heads there, and the jogs of those that have one.
            if self.level_heads_in_hand().is_some() {
                let (jogged, straight) = self.level_jogs();
                groups.push(vec![
                    Item::new(Action::LevelHeads(None), true),
                    Item::new(Action::AddJog, straight),
                    Item::new(Action::RemoveJog, jogged),
                ]);
            }
            if !joins.is_empty() {
                groups.push(vec![
                    Item::new(Action::DisallowJoin, joins.iter().any(|j| *j)),
                    Item::new(Action::AllowJoin, joins.iter().any(|j| !*j)),
                ]);
            }
            // Toposolids with contour labels: all their label lines taken away at once.
            if !self.labelled_toposolids().is_empty() {
                groups.push(vec![Item::new(Action::RemoveContourLabels, true)]);
            }
            // A dimension selected alone may have its references edited.
            if let [id] = self.selection.as_slice()
                && let Some(bimcraft_core::model::Element::Dimension(d)) = m.elements.get(*id)
                && !d.alignment
            {
                let mut items = vec![Item::new(Action::EditDimensionReferences, true)];
                if self.witness_line_in_menu() {
                    items.push(Item::new(Action::DeleteWitnessLine, true));
                }
                groups.push(items);
            }
        }
        // Several dimensions selected: one string made of them.
        if let Some(can) = self.dimensions_to_merge() {
            groups.push(vec![Item::new(Action::MergeDimensions, can.is_ok())]);
        }
        // Nothing selected: the view's own overrides of its elements, for another view or from one.
        if !some && !section_box && self.sketch.is_none() && self.graphic_view().is_some() {
            groups.push(vec![
                Item::new(Action::CopyViewOverrides, self.active_view_id().is_some_and(|v| self.view_has_overrides(v))),
                Item::new(Action::PasteViewOverrides, self.view_overrides_from().is_some_and(|from| Some(from) != self.active_view_id())),
            ]);
        }
        // What the view hides of the selection comes back, as from the ribbon: each only where it would show something.
        // A dependent view's graphics are its parent's, and changed there.
        let (elements, hidden_groups, categories) =
            if self.graphic_view().is_some() { self.hidden_selection() } else { Default::default() };
        let mut unhide = Vec::new();
        if !elements.is_empty() || !hidden_groups.is_empty() {
            unhide.push(Item::new(Action::UnhideElement, true));
        }
        if !categories.is_empty() {
            unhide.push(Item::new(Action::UnhideCategory, true));
        }
        if !unhide.is_empty() {
            groups.push(unhide);
        }
        // The clipboard: the selection to it, and it pasted here (by hand, else to the same place).
        if matches!(
            self.sheet,
            Sheet::Plan(_) | Sheet::Ceiling(_) | Sheet::Section(_) | Sheet::Drafting(_) | Sheet::Paper(_) | Sheet::View3D
        ) {
            groups.push(vec![
                Item::new(Action::Cut, some),
                Item::new(Action::CopyToClipboard, some),
                Item::new(Action::Paste, self.sketch.is_none()),
            ]);
        }
        let zoom = vec![Item::new(Action::ZoomToFit, true), Item::new(Action::ZoomIn, true), Item::new(Action::ZoomOut, true)];
        match self.sheet {
            Sheet::Plan(_) | Sheet::Ceiling(_) | Sheet::Section(_) | Sheet::Drafting(_) | Sheet::Paper(_) => groups.push(zoom),
            Sheet::View3D => {
                groups.push(vec![Item::new(Action::WorkPlane, self.sketch.is_none())]);
                groups.push([vec![Item::new(Action::HomeView, true)], zoom].concat());
            }
            Sheet::Schedule(_) | Sheet::Table(_) | Sheet::Family(..) => {}
        }
        self.placing_items(&mut groups);
        groups
    }

    /// What placing a point offers, first in the menu: Snap From before the rest of the first group, and Place by Start,
    /// Centre or End as the group after it, the one in force ticked.
    fn placing_items(&self, groups: &mut Vec<Vec<Item>>) {
        if self.from_snap.is_none()
            && self.can_snap_from()
            && let Some(first) = groups.first_mut()
        {
            first.insert(0, Item::new(Action::SnapFrom, true));
        }
        if self.anchors() {
            let now = self.anchor_now();
            let anchors =
                crate::canvas::Anchor::ALL.into_iter().map(|a| Item { action: Action::Anchor(a), enabled: true, on: now == Some(a) });
            groups.insert(groups.len().min(1), anchors.collect());
        }
    }

    /// Do what `action` says.
    pub(crate) fn act(&mut self, action: Action) {
        match action {
            Action::Cancel => self.escape(),
            Action::Cut => self.clip_request = Some(crate::clipboard::Request::Cut),
            Action::CopyToClipboard => self.clip_request = Some(crate::clipboard::Request::Copy),
            Action::Paste => {
                self.paste_point = self.menu_at;
                self.clip_request = Some(crate::clipboard::Request::Paste);
            }
            Action::Finish => self.finish_open_shape(),
            Action::FinishPick => self.finish_pattern_lines(),
            Action::SnapFrom => self.start_snap_from(),
            Action::Anchor(a) => self.set_anchor(a),
            Action::ZoomToFit => self.fit(),
            Action::ZoomIn => self.zoom_view(1.25),
            Action::ZoomOut => self.zoom_view(0.8),
            Action::HomeView => self.home3d(),
            Action::EditFamily => {
                if let Some(f) = self.family_in_hand() {
                    self.edit_family(&f);
                }
            }
            Action::EditType => self.edit_type(),
            Action::PutTagBack => {
                let ids = self.moved_tags();
                self.run("modify", json!({"ids": ids, "offset": null}));
            }
            Action::ChangeKeynote => {
                if let Some(id) = self.keynote_selected() {
                    self.change_keynote(id);
                }
            }
            Action::EditSlopes => self.edit_ceiling_slopes(),
            Action::SelectRoom => self.selection = self.tagged_rooms(&self.selection),
            Action::SelectFramingSystem => {
                let m = &self.session.model;
                let of = self.selection.iter().filter_map(|id| bimcraft_core::framing::beams::system_of(m, *id));
                let systems: std::collections::BTreeSet<_> = of.collect();
                if !systems.is_empty() {
                    self.selection = systems.into_iter().collect();
                }
            }
            Action::StraightenLeader | Action::ReattachLeader => {
                let field = if action == Action::StraightenLeader { "leader_bend" } else { "leader_end" };
                self.run("modify", json!({"ids": self.led_tags(field), field: null}));
            }
            Action::SelectAllInstances => self.select_all_instances(),
            Action::SelectInstances(scope) => self.select_instances(serde_json::json!({"ids": self.selection}), scope),
            Action::HideElement => self.hide_selection(false),
            Action::HideCategory => self.hide_selection(true),
            Action::UnhideElement => self.unhide_selection(false),
            Action::UnhideCategory => self.unhide_selection(true),
            Action::Override => {}
            Action::OverrideLayers => self.instance_layers_asked = self.instance_layers_subject().ok(),
            Action::OverrideGraphics => self.override_selection(),
            Action::CopyOverrides => self.copy_overrides(),
            Action::PasteOverrides => self.paste_overrides(),
            Action::CopyViewOverrides => self.copy_view_overrides(self.active_view_id()),
            Action::PasteViewOverrides => {
                let to = self.graphic_view().into_iter().collect();
                self.paste_view_overrides(to);
            }
            Action::CreateGroup => self.create_group(),
            Action::Ungroup => self.ungroup(),
            Action::EditGroup => self.edit_group(),
            Action::AlignMaterial => self.align_material(),
            Action::EditDormerCut => {
                if let Some(id) = self.dormer_cut_in_hand() {
                    self.edit_dormer_cut(id);
                }
            }
            Action::ExcludeMember => self.exclude_selected(),
            Action::RestoreExcluded => self.restore_excluded(),
            Action::Delete => self.delete(),
            Action::PickNewHost => self.start_rehost(),
            Action::DimensionStair => {
                if let Some(id) = self.stair_to_dimension() {
                    self.dimension_stair(id);
                }
            }
            Action::WorkPlane => self.open_work_plane(),
            Action::SelectAlongGrid => self.select_along_grid(),
            Action::SplitTruss => self.split_trusses(false),
            Action::SplitTrussShapes => self.split_trusses(true),
            Action::ResetCrop => self.uncrop_pictures(),
            Action::ReloadCad => {
                for cad in self.linked_cads() {
                    self.run("reload_cad", serde_json::json!({"cad": cad}));
                }
            }
            Action::OpenView => {
                if let Some(&id) = self.selection.first() {
                    self.open_3d(Some(id));
                }
            }
            Action::EditOnSheet => {
                if let Some(&id) = self.selection.first() {
                    self.enter_view(id);
                }
            }
            Action::OpenPlaced => {
                if let Some(&id) = self.selection.first() {
                    self.open_placed(id);
                }
            }
            Action::FinishView | Action::FinishSchedule if self.can_finish_view() => self.leave_view(),
            Action::FinishView | Action::FinishSchedule => {}
            Action::DisallowJoin => self.set_joins(false),
            Action::AllowJoin => self.set_joins(true),
            Action::RemoveContourLabels => self.remove_contour_labels(),
            Action::Pin => self.set_pinned(true),
            Action::BringToFront if self.arrangeable() => self.arrange("front"),
            Action::BringToFront => self.order_pictures(true),
            Action::BringForward => self.arrange("forward"),
            Action::SendToBack if self.arrangeable() => self.arrange("back"),
            Action::SendToBack => self.order_pictures(false),
            Action::SendBackward => self.arrange("backward"),
            Action::Unpin => self.set_pinned(false),
            Action::EditDimensionReferences => self.start_dimension_refs_edit(),
            Action::MergeDimensions => self.merge_dimensions(),
            Action::DeleteWitnessLine => self.delete_witness_line(),
            Action::Repeat => self.repeat_tool(0),
            Action::Recent(None) | Action::ChangeLevel(None) | Action::LevelHeads(None) => {}
            Action::Recent(Some(i)) => self.repeat_tool(usize::from(i)),
            Action::LevelHeads(Some(heads)) => self.set_level_heads(heads),
            Action::AddJog => self.set_level_jogs(true),
            Action::AddRailingPost => self.add_railing_post(),
            Action::RemoveJog => self.set_level_jogs(false),
            Action::ChangeLevel(Some(level)) => {
                self.run("change_level", serde_json::json!({"ids": self.selection, "level": level}));
            }
        }
    }

    /// The levels Change Base Level lists, low to high, each with its elevation; the one every selected element is on already
    /// marked.
    pub(crate) fn level_choices(&self) -> Levels {
        let m = &self.session.model;
        let on: std::collections::BTreeSet<_> =
            self.selection.iter().filter_map(|id| m.elements.get(*id)).filter_map(|e| m.level_of(e)).collect();
        m.levels()
            .into_iter()
            .map(|(id, l)| {
                let here = on.len() == 1 && on.contains(&m.guid(id));
                (id, format!("{}  ({})", l.name, m.with_unit(l.elevation)), here)
            })
            .collect()
    }

    /// Whether the selection is detail elements of one view, which Arrange moves up and down their draw order.
    pub(crate) fn arrangeable(&self) -> bool {
        let m = &self.session.model;
        // A detail group's member draws at its group's place: the group is arranged, never the member alone.
        let mut views = self.selection.iter().map(|id| {
            m.elements
                .get(*id)
                .filter(|_| !bimcraft_core::draw_order::member(m, *id))
                .and_then(|e| bimcraft_core::draw_order::stacked(m, e))
        });
        match views.next() {
            Some(Some((view, ceiling, _, _))) => {
                views.all(|v| v.is_some_and(|(v, c, _, _)| (v, c) == (view, ceiling))) && m.sheet(view).is_none()
            }
            _ => false,
        }
    }

    /// The selected detail elements to the front or back of their view's draw order, or a step up or down it.
    pub(crate) fn arrange(&mut self, to: &str) {
        if self.arrangeable() {
            self.run("arrange", serde_json::json!({"ids": self.selection, "to": to}));
        }
    }

    /// Pin every selected element, or unpin them, as one command; those already as asked are left.
    pub(crate) fn set_pinned(&mut self, pinned: bool) {
        let ids: Vec<bimcraft_core::model::Id> =
            self.selection.iter().copied().filter(|id| self.session.model.is_pinned(*id) != pinned).collect();
        if !ids.is_empty() {
            self.run(if pinned { "pin" } else { "unpin" }, serde_json::json!({"ids": ids}));
        }
    }

    /// Turn the joins of every selected wall and run off or on, as one command: the flag acts on the
    /// whole element, both ends alike, and is saved with it.
    fn set_joins(&mut self, join: bool) {
        let ids: Vec<bimcraft_core::model::Id> = self
            .selection
            .iter()
            .copied()
            .filter(|id| {
                self.session
                    .model
                    .elements
                    .get(*id)
                    .is_some_and(|e| matches!(e, bimcraft_core::model::Element::Wall(_)) || e.run().is_some())
            })
            .collect();
        if !ids.is_empty() {
            self.run("modify", serde_json::json!({"ids": ids, "join": join}));
        }
    }

    /// The linked CAD drawings the selection places, when all it holds are imports of linked drawings; else none.
    fn linked_cads(&self) -> Vec<String> {
        let m = &self.session.model;
        let mut names = Vec::new();
        for id in &self.selection {
            match m.elements.get(*id) {
                Some(bimcraft_core::model::Element::CadImport(ci)) if m.cads.get(&ci.cad).is_some_and(|c| c.path().is_some()) => {
                    if !names.contains(&ci.cad) {
                        names.push(ci.cad.clone());
                    }
                }
                _ => return Vec::new(),
            }
        }
        names
    }

    /// What the menu's lists say now.
    pub(crate) fn menu_lists(&self) -> Lists {
        let recent = self.recent_tools.iter().filter_map(|tool| self.place_title(tool)).map(|name| t(name).to_string()).collect();
        let no_layers = self.instance_layers_subject().err();
        let graphics = self.graphic_view().is_some();
        Lists {
            levels: self.level_choices(),
            recent,
            no_layers,
            graphics,
            copy_overrides: graphics && self.overrides_source().is_some(),
            paste_overrides: graphics && self.overrides_held.is_some() && !self.overrides_takers().is_empty(),
        }
    }

    /// The menu on a view's `response`, doing what's chosen from it.
    pub(crate) fn context_menu(&mut self, response: &Response) {
        if response.secondary_clicked() {
            self.menu_at = response.interact_pointer_pos().or_else(|| response.ctx.pointer_latest_pos());
        }
        let groups = self.context_items();
        let lists = self.menu_lists();
        let mut chosen = None;
        menu(response, &groups, &lists, &mut chosen);
        if let Some(action) = chosen {
            self.act(action);
        }
    }
}
