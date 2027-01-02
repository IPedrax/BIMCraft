//! Every family edited as Revit edits a family: a document that takes the whole window. Its own ribbon (Create and Modify,
//! and for an adaptive family a contextual tab such as "Modify | Reference Points" for what is selected or the tool in hand),
//! Properties on the left with Revit's groups, a Project Browser of the family's views, the view in the middle with its tab and
//! view control bar (an adaptive family's modelling view, or the 3D preview of a family that isn't adaptive), and the Options
//! Bar over it. What the ribbon asks for (Load into Project, closing it) is done after the frame is drawn (`family_asked`);
//! Family Types and Family Category and Parameters are dialogs, as Revit's. The document has its own Undo and Redo, through
//! the draft's history (`Draft`): the project's is never touched until the family is loaded into it.
use super::select_box::Picked;
use super::*;
use crate::Sheet;
use crate::adaptive_view::{self, Draw};
use crate::dock::Palette;
use crate::icons::Icon;
use crate::properties::group_header;
use crate::ribbon;
use crate::{big_button, icon_button, tab_button};
use bimcraft_core::adaptive::{Definition, Evaluated, Plane, PointType, WorkPlane};
use bimcraft_core::family::views::Part as ViewPart;
use bimcraft_core::model::Id;
use bimcraft_core::units::Units;
use egui::{Align2, Event, FontId, Frame, Margin, UiBuilder};

/// Tool identity for a pending snap override. Picks and previews can change without changing the tool.
#[derive(PartialEq)]
pub(crate) struct SnapTool {
    adaptive: (std::mem::Discriminant<Draw>, bool, bool),
    sketch: Option<SketchSnapTool>,
    drawing: Option<bool>,
    painting: Option<bool>,
    cutting: Option<super::cutting::CutTool>,
    symbol: Option<super::views::SymbolKind>,
    modify: Option<&'static str>,
    dimension: Option<bimcraft_core::family::DimKind>,
    picking: Option<super::work_plane::Picking>,
    measuring: bool,
    witnessing: bool,
    aligning: bool,
    pivoting: bool,
    pasting: bool,
    placing: bool,
    zooming: bool,
}

#[derive(PartialEq)]
struct SketchSnapTool {
    guid: bimcraft_core::ids::Guid,
    part: super::sketch::Part,
    shape: Option<bimcraft_core::draw::Shape>,
    axis: bool,
    modify: Option<&'static str>,
}

/// Keep the canvas widget's ID stable while a dialog owns pointer input.
pub(super) fn canvas_response(ui: &mut Ui, pane: Rect, id: UiId, accepts_input: bool) -> egui::Response {
    let mut input = ui.new_child(UiBuilder::new().id_salt(id).max_rect(pane));
    if !accepts_input {
        input.disable();
    }
    input.interact(pane, id, Sense::click_and_drag())
}

/// Row-major tiles in the clear canvas. Every open view has a stable pane as tabs change.
pub(crate) fn family_tile_rects(area: Rect, count: usize) -> Vec<Rect> {
    if count == 0 {
        return Vec::new();
    }
    let columns = (count as f32).sqrt().ceil() as usize;
    let rows = count.div_ceil(columns);
    (0..count)
        .map(|i| {
            let row = i / columns;
            let in_row = (count - row * columns).min(columns);
            let col = i % columns;
            let x0 = area.left() + area.width() * col as f32 / in_row as f32;
            let x1 = area.left() + area.width() * (col + 1) as f32 / in_row as f32;
            let y0 = area.top() + area.height() * row as f32 / rows as f32;
            let y1 = area.top() + area.height() * (row + 1) as f32 / rows as f32;
            Rect::from_min_max(pos2(x0, y0), pos2(x1, y1))
        })
        .collect()
}

fn picked_3d(part: ViewPart) -> Picked {
    match part {
        ViewPart::Form(i) => Picked::Form(i),
        ViewPart::Nested(i) => Picked::Nested(i),
    }
}

fn part_3d(picked: Option<Picked>) -> Option<ViewPart> {
    match picked {
        Some(Picked::Form(i)) => Some(ViewPart::Form(i)),
        Some(Picked::Nested(i)) => Some(ViewPart::Nested(i)),
        _ => None,
    }
}

/// The connectors drawn over {3D}, the hit from the displayed picture, then the other parts along the picking ray.
fn family_hits_3d(ed: &FamilyEditor, connectors: Vec<usize>, picture: Option<Id>, owners: Vec<Id>) -> Vec<Picked> {
    let mut hits: Vec<_> = connectors.into_iter().map(Picked::Connector).collect();
    if let Some(staged) = &ed.scene3d {
        // Connectors are overlays. Beneath them a foreground host wall covers the family's parts.
        let front = picture.or_else(|| owners.first().copied());
        if !front.is_some_and(|id| staged.model.wall(id).is_some()) {
            let parts = picture.into_iter().chain(owners).filter_map(|id| staged.part.get(&id).copied());
            for part in parts {
                let hit = picked_3d(part);
                if staged.visible_parts.contains(&part) && !hits.contains(&hit) {
                    hits.push(hit);
                }
            }
        }
    }
    // Select Pinned Elements off (FE-17): what is pinned is passed over.
    let pickable = |p: Picked| ed.selecting.pins || !ed.is_pinned(p);
    hits.retain(|p| ed.holds(*p) && pickable(*p) && !matches!(*p, Picked::Form(i) if ed.forms[i].void));
    hits
}

/// What the family document keeps of its own: its history.
#[derive(Default)]
pub(crate) struct State {
    /// Committed draft generation for passive tile pictures; in-progress edits wait for release.
    pub(super) revision: u64,
    /// The draft before each step, newest last, and the steps undone.
    undo: Vec<Draft>,
    redo: Vec<Draft>,
    /// The draft as the last step left it: what an edit still going on (a drag, a field being typed in, a dialog) began from.
    mark: Option<Draft>,
    /// The draft when the dialog open was, which its Cancel goes back to.
    pub(super) dialog_saved: Option<Draft>,
    /// What Load into Project was refused for: said until the draft changes.
    pub(super) refused: Option<String>,
    /// The draft as it was opened, last saved to a file or the Favorites, or last loaded into the project: any other has
    /// unsaved changes.
    clean: Option<Draft>,
    /// Revit's Preview Visibility: the preview shows the family as placed, the forms its type hides left out, rather than
    /// ghosted. The view's own: no part of the draft, so neither saved nor a step of its history.
    pub(super) preview_visibility: bool,
    /// Temporary Hide/Isolate: what the view hides for now (`temp_hide.rs`). The view's own, as Preview Visibility.
    pub(super) temp: super::temp_hide::Temp,
    /// Load into Project and Close went in: the document closes once the frame's work is done.
    pub(super) loaded_to_close: bool,
    /// Why Family Category and Parameters' Apply or OK was refused, while the draft is as it was then.
    options_refused: Option<(Draft, String)>,
    /// What Family Category and Parameters' category list is filtered by, and whether the list has been shown since it opened.
    category_filter: String,
    category_shown: bool,
}

/// The most steps the document's history keeps.
const STEPS: usize = 100;

/// What a step of the document's history holds: what is typed (even when it doesn't build yet) and the adaptive definition.
#[derive(Clone, PartialEq)]
pub(super) struct Draft {
    name: String,
    category: Category,
    operation: Option<Operation>,
    params: Vec<ParamText>,
    types: Vec<(String, BTreeMap<String, String>)>,
    forms: Vec<FormText>,
    symbols: Vec<SymbolText>,
    /// Its own subcategories (#472), as its Object Styles edits them.
    subcategories: Vec<bimcraft_core::subcategory::FamilySubcategory>,
    connectors: Vec<super::connectors::ConnectorText>,
    adaptive: Option<Definition>,
    picked: usize,
    /// Its reference planes: drawn and moved in its plans and elevations.
    planes: Vec<RefPlane>,
    /// Its reference lines: drawn, pivoted and deleted in its plans and elevations.
    lines: Vec<RefLine>,
    model_lines: Vec<bimcraft_core::family::ModelLine>,
    /// Its dimensions: drawn, labelled and locked in its plans and elevations.
    dimensions: Vec<bimcraft_core::family::FamilyDimension>,
    /// Its options: Family Category and Parameters' table, Properties' Other group.
    options: super::options::OptionsText,
    /// Its nested families and their instances (T6a).
    nested: Vec<bimcraft_core::family::NestedFamily>,
    images: BTreeMap<String, bimcraft_core::texture::Picture>,
    nested_instances: Vec<bimcraft_core::family::NestedInstance>,
    /// Its own text types: made, changed and renamed in Text Type Properties.
    text_types: BTreeMap<String, bimcraft_core::text::TextType>,
    profile: Vec<bimcraft_core::family::sketch::FormLine>,
    styles: super::OwnStyles,
    /// Its groups and arrays.
    groups: Vec<bimcraft_core::family::groups::Group>,
    arrays: Vec<bimcraft_core::family::groups::GroupArray>,
}

impl Draft {
    /// The same draft under name `name`: what a family saved to a file is, named after it.
    pub(super) fn renamed(mut self, name: &str) -> Draft {
        self.name = name.to_string();
        self
    }

    pub(super) fn of(ed: &FamilyEditor) -> Draft {
        Draft {
            name: ed.name.clone(),
            category: ed.category,
            operation: ed.operation,
            params: ed.params.clone(),
            types: ed.types.clone(),
            forms: ed.forms.clone(),
            symbols: ed.symbols.clone(),
            subcategories: ed.subcategories.clone(),
            connectors: ed.connectors.clone(),
            adaptive: ed.adaptive.clone(),
            picked: ed.picked,
            planes: ed.planes.clone(),
            lines: ed.lines.clone(),
            model_lines: ed.model_lines.clone(),
            dimensions: ed.dimensions.clone(),
            options: ed.options.clone(),
            nested: ed.nested.clone(),
            images: ed.images.clone(),
            nested_instances: ed.nested_instances.clone(),
            text_types: ed.text_types.clone(),
            profile: ed.profile.clone(),
            styles: ed.styles.clone(),
            groups: ed.groups.clone(),
            arrays: ed.arrays.clone(),
        }
    }

    pub(super) fn restore(self, ed: &mut FamilyEditor) {
        // The forms as they stand before the step, each by the tag it keeps while the document is open: what Select Previous
        // would bring back follows its forms to where the step puts them (FE-20).
        let tags: Vec<u64> = ed.forms.iter().map(|f| f.tag).collect();
        // And the symbols, connectors and nested instances, which it follows by their GUIDs or keeps where the step left
        // them as they were.
        let (symbols, connectors, nested) = (ed.symbols.clone(), ed.connectors.clone(), ed.nested_instances.clone());
        ed.name = self.name;
        ed.category = self.category;
        ed.operation = self.operation;
        ed.params = self.params;
        ed.types = self.types;
        ed.forms = self.forms;
        ed.symbols = self.symbols;
        ed.subcategories = self.subcategories;
        ed.connectors = self.connectors;
        ed.adaptive = self.adaptive;
        ed.picked = self.picked;
        ed.planes = self.planes;
        ed.lines = self.lines;
        ed.model_lines = self.model_lines;
        ed.dimensions = self.dimensions;
        ed.options = self.options;
        ed.nested = self.nested;
        ed.images = self.images;
        ed.nested_instances = self.nested_instances;
        ed.text_types = self.text_types;
        ed.profile = self.profile;
        ed.styles = self.styles;
        ed.groups = self.groups;
        ed.arrays = self.arrays;
        // What is selected and no longer there goes from the selection.
        let nodes = ed.adaptive.as_ref().map(|d| d.nodes.iter().map(|n| n.id.clone()).collect::<Vec<_>>()).unwrap_or_default();
        ed.modeller.selection.retain(|id| nodes.contains(id));
        // What Select Previous would bring back names a form, a symbol, a connector and a nested instance by its place, which
        // the step may have given to another: a form is followed by its tag; a symbol, a connector and a nested instance by
        // their GUIDs (`followed`); a plane, a line and a dimension are named by their GUIDs; and what has nothing to follow
        // it by is let go rather than mistaken for another.
        use super::select_box::Picked;
        ed.selection.follow_previous(|p| match p {
            Picked::Form(i) => {
                let tag = tags.get(i)?;
                ed.forms.iter().position(|f| f.tag == *tag).map(Picked::Form)
            }
            Picked::Plane(_) | Picked::Line(_) | Picked::ModelLine(_) | Picked::Dimension(_) => Some(p),
            Picked::Symbol(i) => followed(&symbols, &ed.symbols, i, |s| s.ident.1).map(Picked::Symbol),
            Picked::Connector(i) => followed(&connectors, &ed.connectors, i, |c| c.guid()).map(Picked::Connector),
            Picked::Nested(i) => followed(&nested, &ed.nested_instances, i, |n| n.guid).map(Picked::Nested),
        });
        ed.prune_selection();
        ed.problem = None;
    }
}

/// Where what was at place `i` of `before` is in `after`, a step of the document's history between them: by its GUID, or,
/// with none yet (made since the family was last loaded), at its place while the step left it there as it was. None where
/// it is gone, or can't be told from another.
fn followed<T: PartialEq>(before: &[T], after: &[T], i: usize, guid: impl Fn(&T) -> bimcraft_core::ids::Guid) -> Option<usize> {
    let was = before.get(i)?;
    let g = guid(was);
    if g.is_nil() { (after.get(i) == Some(was)).then_some(i) } else { after.iter().position(|x| guid(x) == g) }
}

impl FamilyEditor {
    pub(crate) fn snap_tool(&self) -> SnapTool {
        let v = &self.views;
        SnapTool {
            adaptive: (
                std::mem::discriminant(&self.modeller.tool),
                matches!(self.modeller.tool, Draw::Move { copy: true, .. }),
                self.modeller.picking_plane,
            ),
            sketch: self.sketch.as_ref().map(|s| SketchSnapTool {
                guid: s.guid,
                part: s.part,
                shape: s.tool,
                axis: s.axis_tool,
                modify: s.edit.map(|t| t.label()),
            }),
            drawing: v.drawing.map(|_| v.drawing_line),
            painting: v.painting,
            cutting: v.cutting.map(|c| c.mode),
            symbol: v.symbol.as_ref().map(|s| s.kind),
            modify: v.modify.as_ref().map(|m| m.tool.label()),
            dimension: v.dimensioning.as_ref().map(|_| v.dim_kind),
            picking: v.picking,
            measuring: v.measuring.is_some(),
            witnessing: v.witnessing.is_some(),
            aligning: v.aligning.is_some(),
            pivoting: v.pivoting.is_some(),
            pasting: self.pasting(),
            placing: self.placing.is_some(),
            zooming: self.zoom_region_armed(),
        }
    }

    /// A passive pane may stage a different view, but cannot replace the active pane's error.
    pub(crate) fn passive_picture<T>(&mut self, paint: impl FnOnce(&mut Self) -> T) -> T {
        let problem = self.problem.take();
        let painted = paint(self);
        self.problem = problem;
        painted
    }

    /// Re-arm the document's last tool from its initial state. Commands that directly edit the draft are never recorded.
    pub(crate) fn repeat_last_tool(&mut self) -> Result<(), String> {
        let Some(action) = self.last_tool else {
            return Err(t("Repeat Last Command: no tool has been picked in this family yet.").to_string());
        };
        if let Some(tool) = super::modify::found(action) {
            return self.modify_tool_on(tool);
        }
        if let Some(mode) = super::cutting::CutTool::of(action) {
            return self.cutting_tool(mode);
        }
        // Paint and Remove Paint, which show {3D} themselves.
        if let Some(remove) = [("Paint", false), ("Remove Paint", true)].iter().find(|(name, _)| *name == action).map(|(_, r)| *r) {
            self.paint_tool(remove);
            return Ok(());
        }
        // The tools that draw or pick in a plan or an elevation (Align in {3D} too) say so elsewhere, as their buttons do.
        let in_2d = self.editing_2d() || (action == "Align" && self.aligns_in_3d());
        if !in_2d && action != "Component" {
            return Err(tf("{} works in a plan or an elevation.", &[t(action)]));
        }
        match action {
            "Reference Plane" => self.reference_plane_tool(),
            "Reference Line" => self.reference_line_tool(),
            "Aligned Dimension" => self.dimension_tool(),
            "Angular Dimension" => self.radial_tool(bimcraft_core::family::DimKind::Angular),
            "Radial Dimension" => self.radial_tool(bimcraft_core::family::DimKind::Radial),
            "Diameter Dimension" => self.radial_tool(bimcraft_core::family::DimKind::Diameter),
            "Align" => self.align_tool(),
            "Measure" => self.measure_tool(),
            "Edit Witness Lines" => self.witness_tool(),
            "Component" => {
                let chosen = self.last_component.clone();
                self.component_tool();
                if let Some(chosen) =
                    chosen.filter(|(family, ty)| self.nested.iter().any(|n| n.name == *family && n.family.types.contains_key(ty)))
                {
                    self.placing = Some(chosen.clone());
                    self.last_component = Some(chosen);
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// Whether something of the family's own is selected that Delete takes away: a form, a plane of its own (a datum stays), a
    /// dimension, a nested instance, a reference line, a symbol or a connector, one or several (FE-1).
    pub(crate) fn deletable(&self) -> bool {
        self.deletable_picked()
    }

    /// Delete (DE, the Delete key, the ribbon's Delete): what is selected taken away, all of it in one step, with what depends
    /// on it, or why not (`select_box.rs`).
    pub(crate) fn delete_selected(&mut self) -> Result<(), String> {
        if let Some(d) = self.adaptive.as_mut() {
            adaptive_view::delete(d, &mut self.modeller);
            return Ok(());
        }
        self.delete_picked()
    }

    /// The Select panel's Modify: every tool put down and the selection let go, all of it (FE-1).
    pub(crate) fn modify_tool(&mut self) {
        self.modeller.tool = Draw::Modify;
        self.modeller.picking_plane = false;
        self.views.drawing = None;
        self.views.measuring = None;
        self.views.cutting = None;
        self.views.painting = None;
        self.views.picking = None;
        self.views.dimensioning = None;
        self.views.witnessing = None;
        self.views.aligning = None;
        self.views.pivoting = None;
        self.views.modify = None;
        self.views.pasting = None;
        self.let_everything_go();
    }

    /// The draft as it is now, for `saved_as` once it has been saved.
    pub(super) fn draft(&self) -> Draft {
        Draft::of(self)
    }

    /// The draft made `d` again, as Undo makes a step: what a refused drag puts back.
    pub(super) fn put_back(&mut self, d: Draft) {
        d.restore(self);
    }

    /// The draft `d` was saved or loaded into the project: changes are counted from it.
    pub(super) fn saved_as(&mut self, d: Draft) {
        self.document.clean = Some(d);
    }

    /// Whether Preview Visibility is on: the preview shows the family as placed.
    pub(crate) fn preview_visibility(&self) -> bool {
        self.document.preview_visibility
    }

    /// Whether the draft has changes not saved or loaded into the project since it was opened.
    pub(crate) fn unsaved(&self) -> bool {
        self.document.clean.as_ref().is_some_and(|clean| *clean != Draft::of(self))
    }

    /// Whether a dialog of the document's is open: Family Types, Family Category and Parameters, or an association.
    pub(crate) fn modal(&self) -> bool {
        self.dialog.is_some()
            || self.array_asking
            || self.text_type_open
            || self.label_dialog.is_some()
            || self.purging()
            || self.finding()
            || self.associating.is_some()
            || self.views.unsatisfied.is_some()
            || self.views.creating.is_some()
            || self.views.dialog.is_some()
            || self.views.go_to.is_some()
            || self.selecting()
            || self.views.paste_views.is_some()
    }

    /// How many steps the document's history can undo: what a test reads to see that a refused edit left none.
    #[cfg(test)]
    pub(crate) fn steps(&self) -> usize {
        self.document.undo.len()
    }

    /// The document's history, at the end of a frame: Undo or Redo when `ask` says so, else a step for what changed since the
    /// last one, once nothing is going on any more (no button held, no field being typed in, no dialog open), so a drag, a
    /// word typed or a dialog's whole visit is one step. Cancel in a dialog puts back what it began from, leaving no step.
    pub(super) fn history(&mut self, ctx: &Context, ask: &Asked) {
        // Undo and Redo give up a handle being dragged, the form put back as it was before it.
        if ask.undo || ask.redo {
            self.document.revision = self.document.revision.wrapping_add(1);
            ctx.request_repaint();
            self.cancel_drags();
            self.modify_fresh();
        }
        // What the frame took away from the draft goes from the selection too (FE-1).
        self.prune_selection();
        let now = Draft::of(self);
        let Some(mark) = self.document.mark.take() else {
            // The document's first frame: the draft as it was opened.
            self.document.clean.get_or_insert_with(|| now.clone());
            self.document.mark = Some(now);
            return;
        };
        if ask.undo || ask.redo {
            self.document.refused = None;
            // An edit not made a step yet is one now, and the first undone.
            let mut current = now;
            if mark != current {
                self.document.undo.push(mark);
                self.document.redo.clear();
            }
            let (from, to) = if ask.undo {
                (&mut self.document.undo, &mut self.document.redo)
            } else {
                (&mut self.document.redo, &mut self.document.undo)
            };
            if let Some(step) = from.pop() {
                to.push(current);
                current = step.clone();
                step.restore(self);
            }
            self.document.mark = Some(current);
            return;
        }
        // A text being written is one step too, kept until it is finished (`writing.rs`).
        let busy = self.modal() || self.writing.is_some() || ctx.input(|i| i.pointer.any_down()) || ctx.text_edit_focused();
        if busy {
            self.document.mark = Some(mark);
            return;
        }
        if mark != now {
            self.document.revision = self.document.revision.wrapping_add(1);
            ctx.request_repaint();
            // What was refused is no longer what is there.
            self.document.refused = None;
            if self.document.undo.len() >= STEPS {
                self.document.undo.remove(0);
            }
            self.document.undo.push(mark);
            self.document.redo.clear();
        }
        self.document.mark = Some(now);
    }
}

/// The Dimension panel: Aligned Dimension, Angular, Radial and Diameter, on the Create tab and, while a form is
/// sketched, on its contextual tab, greyed in {3D} and where a sketch's plane isn't seen flat, saying why.
pub(super) fn dimension_panel(ui: &mut Ui, ed: &mut FamilyEditor) {
    let why = if ed.sketching() { ed.sketch_undimensionable() } else { None };
    let usable = ed.editing_2d() && why.is_none();
    let why = t(why.unwrap_or(msg!("Dimensions are drawn in a plan or an elevation, not in {3D}.")));
    ribbon::panel(ui, msg!("Dimension"), |ui| {
        let tip =
            msg!("Aligned Dimension (DI): pick parallel reference planes, extrusion ends or lines of forms, then click where it goes");
        let on = ed.views.dimensioning.is_some();
        let aligned = ed.views.dim_kind == bimcraft_core::family::DimKind::Aligned;
        if ui
            .add_enabled_ui(usable, |ui| big_button(ui, Icon::Dimension, msg!("Aligned Dimension"), on && aligned, tip))
            .inner
            .on_disabled_hover_text(why)
            .clicked()
        {
            ed.dimension_tool();
        }
        // The angles between lines that cross; a circle or an arc of a sketch, its radius or its diameter
        //.
        for (kind, icon, label, tip) in [
            (
                bimcraft_core::family::DimKind::Angular,
                Icon::Angular,
                msg!("Angular"),
                msg!(
                    "Angular Dimension: pick reference lines, reference planes or lines of forms that cross, then click where its arc goes"
                ),
            ),
            (
                bimcraft_core::family::DimKind::Radial,
                Icon::Radial,
                msg!("Radial"),
                msg!("Radial Dimension: pick a circle or an arc of a form's sketch, then click where it goes"),
            ),
            (
                bimcraft_core::family::DimKind::Diameter,
                Icon::Diameter,
                msg!("Diameter"),
                msg!("Diameter Dimension: pick a circle or an arc of a form's sketch, then click where it goes"),
            ),
        ] {
            let lit = on && ed.views.dim_kind == kind;
            let r = ui.add_enabled_ui(usable, |ui| crate::small_button(ui, icon, label, lit, tip)).inner;
            if r.on_disabled_hover_text(why).clicked() {
                ed.radial_tool(kind);
            }
        }
    });
}

/// What the status bar asks for while a dimension tool of `kind` is on, in sketch mode or not.
fn dimension_prompt(kind: bimcraft_core::family::DimKind) -> &'static str {
    match kind {
        bimcraft_core::family::DimKind::Angular => {
            msg!("Click lines that cross (reference lines, reference planes, lines of forms), then click where the dimension goes.")
        }
        bimcraft_core::family::DimKind::Radial | bimcraft_core::family::DimKind::Diameter => {
            msg!("Click a circle or an arc, then click where the dimension goes.")
        }
        bimcraft_core::family::DimKind::Aligned => {
            msg!("Click parallel reference planes, extrusion ends or lines of forms, then click where the dimension goes.")
        }
    }
}

/// The contextual tab for what the family document has in hand: the tool, else what is selected, as Revit names them.
fn context(ed: &FamilyEditor) -> Option<&'static str> {
    let m = &ed.modeller;
    match m.tool {
        Draw::Point => return Some(msg!("Modify | Place Reference Point")),
        Draw::Line(_) => return Some(msg!("Modify | Place Lines")),
        Draw::Modify | Draw::Move { .. } | Draw::Rotate { .. } => {}
    }
    // A form of a family that isn't adaptive, selected.
    if ed.adaptive.is_none() {
        if let Some(title) = ed.sketch_title() {
            return Some(title);
        }
        if ed.group_edit.is_some() {
            return Some(msg!("Edit Group"));
        }
        if ed.arraying() {
            return Some(msg!("Modify | Array"));
        }
        if ed.drawing_lines() {
            return Some(if ed.drawing_model_lines() {
                msg!("Modify | Place Model Lines")
            } else if ed.category.is_paper() {
                msg!("Modify | Place Lines")
            } else {
                msg!("Modify | Place Symbolic Lines")
            });
        }
        // Paint and Remove Paint, named as the project names the tool.
        if let Some(remove) = ed.views.painting {
            return Some(if remove { msg!("Remove Paint") } else { msg!("Paint") });
        }
        if ed.editing_2d() && ed.views.drawing.is_some() && ed.views.drawing_line {
            return Some(msg!("Modify | Place Reference Line"));
        }
        if ed.editing_2d() && ed.views.drawing.is_some() {
            return Some(msg!("Modify | Place Reference Plane"));
        }
        if ed.placing.is_some() {
            return Some(msg!("Modify | Place Component"));
        }
        if ed.picked_group().is_some() {
            return Some(msg!("Modify | Groups"));
        }
        // Several selected (FE-1): the tab named for a selection of more than one.
        if ed.selection.len() > 1 {
            return Some(msg!("Modify | Multi-Select"));
        }
        if ed.selected_nested().is_some() {
            return Some(msg!("Modify | Nested Instance"));
        }
        if ed.editing_2d() && ed.views.dimensioning.is_some() {
            return Some(msg!("Modify | Place Dimensions"));
        }
        if (ed.editing_2d() || ed.aligns_in_3d()) && ed.views.aligning.is_some() {
            return Some(msg!("Modify | Align"));
        }
        if ed.selected_dimension().is_some() {
            return Some(msg!("Modify | Dimensions"));
        }
        if ed.editing_2d() && ed.views.pivoting.is_some() {
            return Some(msg!("Modify | Pivot"));
        }
        if ed.selected_plane().is_some() {
            return Some(msg!("Modify | Reference Planes"));
        }
        if ed.selected_line().is_some() {
            return Some(msg!("Modify | Reference Lines"));
        }
        if ed.selected_model_line().is_some() {
            return Some(msg!("Modify | Model Lines"));
        }
        // A profile's lines, the outline's or symbolic, one or several, are Revit's Modify | Lines.
        let profile = ed.category == bimcraft_core::family::Category::Profile;
        if ed.lines_selected().is_some() {
            return Some(msg!("Modify | Lines"));
        }
        if !ed.picked_webs().is_empty() {
            return Some(msg!("Modify | Webs"));
        }
        if let Some(i) = ed.selected_symbol() {
            return Some(if profile && ed.symbol_is_line(i) { msg!("Modify | Lines") } else { msg!("Modify | Symbols") });
        }
        if ed.selected_connector().is_some() {
            return Some(msg!("Modify | Connectors"));
        }
        // A Modify tool in hand with nothing selected (Offset): its Options Bar still shows.
        if profile && ed.selected_form().is_some() {
            return Some(msg!("Modify | Lines"));
        }
        return ed.selected_form().map(|i| form_context(ed, i)).or_else(|| ed.views.modify.as_ref().map(|_| msg!("Modify | Offset")));
    }
    let d = ed.adaptive.as_ref()?;
    let r = d.evaluate(&ed.values(), &d.preview);
    let mut kinds = m.selection.iter().map(|id| match r.values.get(id.as_str()) {
        Some(Evaluated::Point { .. }) if d.point_type(id).is_some() => 0,
        Some(Evaluated::Curve { .. }) => 1,
        _ => 2,
    });
    let first = kinds.next()?;
    if kinds.any(|k| k != first) {
        return Some(msg!("Modify | Multi-Select"));
    }
    Some(match first {
        0 => msg!("Modify | Reference Points"),
        1 => msg!("Modify | Lines"),
        _ => msg!("Modify | Form"),
    })
}

/// A selected form's contextual tab, named for its kind as Revit's (Modify | Extrusion, Modify | Void Blend); a mesh from a
/// file, Modify | Form.
fn form_context(ed: &FamilyEditor, i: usize) -> &'static str {
    use bimcraft_core::family::forms::FormKind;
    let Some(f) = ed.forms.get(i).filter(|f| !f.mesh()).and_then(|f| f.form().ok()) else { return msg!("Modify | Form") };
    match (f.kind(), f.void) {
        (FormKind::Extrusion, false) => msg!("Modify | Extrusion"),
        (FormKind::Blend, false) => msg!("Modify | Blend"),
        (FormKind::Revolve, false) => msg!("Modify | Revolve"),
        (FormKind::Sweep, false) => msg!("Modify | Sweep"),
        (FormKind::SweptBlend, false) => msg!("Modify | Swept Blend"),
        (FormKind::Extrusion, true) => msg!("Modify | Void Extrusion"),
        (FormKind::Blend, true) => msg!("Modify | Void Blend"),
        (FormKind::Revolve, true) => msg!("Modify | Void Revolve"),
        (FormKind::Sweep, true) => msg!("Modify | Void Sweep"),
        (FormKind::SweptBlend, true) => msg!("Modify | Void Swept Blend"),
        (FormKind::Code, false) => msg!("Modify | Model by Code"),
        (FormKind::Code, true) => msg!("Modify | Void Model by Code"),
    }
}

/// What a family document's view tab and title call its view.
pub(crate) const VIEW: &str = "{3D}";

impl BimApp {
    /// A tiled {3D} that is not active is a cached processor picture, with no orbit or pick input.
    fn family_tile_3d(&mut self, ui: &Ui, ed: &mut FamilyEditor, pane: Rect, freeze: bool) {
        use bimcraft_core::graphics::Look;
        use bimcraft_core::view3d::{AZIMUTH, ELEVATION, Scene};
        let painter = ui.painter_at(pane);
        painter.rect_filled(pane, 0.0, crate::canvas::color(bimcraft_core::render::PAPER));
        if !(freeze && ed.views.tile_3d.is_some()) {
            let size = [pane.width().clamp(64.0, 2400.0) as u32, pane.height().clamp(64.0, 1600.0) as u32];
            let (azimuth, elevation) = ed.orbit.camera.map(|c| (c.azimuth, c.elevation)).unwrap_or((AZIMUTH, ELEVATION));
            let mut h = std::collections::hash_map::DefaultHasher::new();
            (
                ed.document.revision,
                ed.picked,
                ed.document.preview_visibility,
                ed.temporary(),
                ed.views.detail,
                ed.views.kept.key(None),
                ed.selected_form(),
                self.session.model.materials.len(),
                self.session.model.images.len(),
                crate::style::canvas_dark(),
            )
                .hash(&mut h);
            serde_json::to_string(&ed.preview_params).unwrap_or_default().hash(&mut h);
            (azimuth.to_bits(), elevation.to_bits()).hash(&mut h);
            let key = (h.finish(), size);
            if ed.views.tile_3d.as_ref().is_none_or(|c| c.key != key) {
                ed.stage_3d(&self.session.model);
                // A draft {3D} can't be staged for keeps the last picture.
                if let Some(staged) = ed.scene3d.as_ref().filter(|_| ed.problem.is_none()) {
                    let scene = Scene::new(&staged.model);
                    let look = Look::of_3d(&staged.model);
                    let cam = scene.fit_in(azimuth, elevation, size[0], size[1], &look);
                    let image = scene.render_in(&cam, &[], &look);
                    let pixels = image
                        .rgba
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .map(|p| crate::canvas::color(bimcraft_core::render::Rgb(p[0], p[1], p[2])))
                        .collect();
                    let picture = egui::ColorImage::new([image.width as usize, image.height as usize], pixels);
                    let texture = ui.ctx().load_texture("family-tile-3d", picture, egui::TextureOptions::NEAREST);
                    ed.views.tile_3d = Some(super::views::Tile3d { key, texture });
                }
            }
        }
        if let Some(tile) = &ed.views.tile_3d {
            painter.image(tile.texture.id(), pane, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
    }

    /// Whether a family document has the window: a family open in the Family Editor.
    pub(crate) fn family_doc(&self) -> bool {
        self.active_family().is_some()
    }

    /// The title the window and its title bar give a family document: the family and its view.
    pub(crate) fn family_title(&self) -> Option<String> {
        let ed = self.active_family()?;
        let view = if ed.category.is_paper() { super::paper_view_name(ed.category).to_string() } else { ed.view_title(ed.views.shown) };
        Some(format!("{} · {}", ed.title(), view))
    }

    /// The family document's ribbon: its tabs, then the active tab's panels, folding to fit as the project's do.
    pub(crate) fn family_ribbon(&mut self, ui: &mut Ui) {
        let Some(mut ed) = self.take_family() else { return };
        // The contextual tab comes up when it appears or changes, and goes back to the tab it came from when it goes.
        let now = context(&ed);
        let seen = UiId::unique("family-context");
        let before = ui.ctx().data(|d| d.get_temp::<Option<&'static str>>(seen)).flatten();
        if now.is_some() && now != before && ed.doc_tab != DocTab::Context {
            ed.doc_back = ed.doc_tab;
            ed.doc_tab = DocTab::Context;
        }
        if now.is_none() && ed.doc_tab == DocTab::Context {
            ed.doc_tab = ed.doc_back;
        }
        ui.ctx().data_mut(|d| d.insert_temp(seen, now));
        // A 2D family has no Annotate tab: its tools are on Create.
        if ed.category.is_paper() {
            for tab in [&mut ed.doc_tab, &mut ed.doc_back] {
                if *tab == DocTab::Annotate {
                    *tab = DocTab::Create;
                }
            }
        }
        Frame::new().inner_margin(Margin { left: 6, right: 6, top: 5, bottom: 5 }).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for (tab, label) in [
                    (DocTab::Create, msg!("Create")),
                    (DocTab::Insert, msg!("Insert")),
                    (DocTab::Annotate, "Annotate"),
                    (DocTab::View, msg!("View")),
                    (DocTab::Manage, msg!("Manage")),
                    (DocTab::Modify, "Modify"),
                ] {
                    // A 2D family draws on its Create tab: it has no Annotate tab.
                    if tab == DocTab::Annotate && ed.category.is_paper() {
                        continue;
                    }
                    if tab_button(ui, label, ed.doc_tab == tab, false).clicked() {
                        ed.doc_tab = tab;
                    }
                }
                if let Some(name) = now
                    && tab_button(ui, name, ed.doc_tab == DocTab::Context, true).clicked()
                {
                    ed.doc_tab = DocTab::Context;
                }
            });
        });
        let base = ui.min_rect();
        ui.painter().hline(base.x_range(), base.bottom(), Stroke::new(1.0, pal().border));
        self.ribbon_bottom = ui.min_rect().left_bottom();
        Frame::new().inner_margin(Margin { left: 6, right: 6, top: 4, bottom: 4 }).show(ui, |ui| {
            let key = UiId::unique(("family-ribbon-widths", ed.doc_tab as u8));
            let room = ui.available_width();
            let tab = format!("family:{}", ed.doc_tab.key());
            ribbon::set_tab(&tab);
            ribbon::begin_tab();
            ScrollArea::horizontal().id_salt(("family-ribbon", ed.doc_tab as u8)).auto_shrink([false, true]).show(ui, |ui| {
                ribbon::tab(ui, key, room, |ui| {
                    ui.horizontal(|ui| self.family_panels(ui, &mut ed));
                });
            });
            if ribbon::drawn_panels() == 0 && ribbon::hidden_panels() > 0 {
                self.empty_tab_notice(ui, &tab);
            }
        });
        self.put_family(ed);
    }

    /// The panels of the family document's active tab, as Revit's family editor lays them out: Create (drawing), Insert, View,
    /// Manage, Modify (editing what is selected), and the contextual tab, Modify's panels with the selection's own. A tool
    /// BIMCraft does not have yet shows where Revit has it, greyed.
    fn family_panels(&mut self, ui: &mut Ui, ed: &mut FamilyEditor) {
        let values = ed.values();
        let (points, lines) = match ed.adaptive.as_ref() {
            Some(d) => adaptive_view::selected(d, &ed.modeller, &values),
            None => (Vec::new(), Vec::new()),
        };
        let tab = ed.doc_tab;
        let drawing = !matches!(ed.modeller.tool, Draw::Modify);
        let adaptive = ed.adaptive.is_some();
        // Sketch mode (F5): its contextual tab alone, as Revit's "Modify | Create Extrusion".
        if ed.sketching() {
            self.select_and_properties(ui, ed);
            self.form_sketch_panels(ui, ed);
            return;
        }
        if matches!(tab, DocTab::Create | DocTab::Modify | DocTab::Context) {
            self.select_and_properties(ui, ed);
        }
        match tab {
            DocTab::Create if adaptive => {
                draw_panel(ui, ed);
                work_plane_panel(ui, ed);
            }
            // A family that isn't adaptive is made of forms drawn in sketches, which BIMCraft doesn't have yet: its forms are
            // added and edited in Properties.
            // A 2D family draws its lines, texts, labels, dots and regions here: it has no forms and no Annotate tab.
            DocTab::Create if ed.category.is_paper() => self.paper_detail_panel(ui, ed),
            // A profile is drawn with lines, as Revit's Profile template is: its Detail panel, the outline's lines (which a
            // sweep builds) or its symbolic lines (drawn where a sweep is cut square), by the Subcategory chosen.
            DocTab::Create if ed.category == bimcraft_core::family::Category::Profile => profile_detail_panel(ui, ed),
            DocTab::Create if ed.is_truss() => super::truss::webs_panel(ui, ed),
            DocTab::Create => ribbon::panel(ui, msg!("Forms"), |ui| {
                // Extrusion and Revolve sketch on the work plane (F5); Blend, Sweep and Swept Blend too (F6).
                use bimcraft_core::family::forms::FormKind;
                let tip = msg!("Extrusion: sketch a profile on the work plane, extruded along its normal");
                if big_button(ui, Icon::Extrusion, msg!("Extrusion"), false, tip).clicked() {
                    ed.create_form(FormKind::Extrusion, false);
                }
                let tip = msg!("Blend: sketch a base and a top on the work plane, joined between their two ends");
                if big_button(ui, Icon::Blend, msg!("Blend"), false, tip).clicked() {
                    ed.create_form(FormKind::Blend, false);
                }
                let tip = msg!("Revolve: sketch a profile and an axis line on the work plane, turned about the axis");
                if big_button(ui, Icon::Revolve, msg!("Revolve"), false, tip).clicked() {
                    ed.create_form(FormKind::Revolve, false);
                }
                let tip = msg!("Sweep: sketch or pick a path on the work plane, then a profile square to it, swept along it");
                if big_button(ui, Icon::Sweep, msg!("Sweep"), false, tip).clicked() {
                    ed.create_form(FormKind::Sweep, false);
                }
                let tip = msg!("Swept Blend: a path with two ends, and a profile at each, one turning into the other along it");
                if big_button(ui, Icon::SweptBlend, msg!("Swept Blend"), false, tip).clicked() {
                    ed.create_form(FormKind::SweptBlend, false);
                }
                let tip = msg!(
                    "Model by Code: a form written as code that reads the family's parameters, for shapes beyond a sketch, still parametric"
                );
                if big_button(ui, Icon::ModelByCode, msg!("Model by Code"), false, tip).clicked() {
                    ed.create_form(FormKind::Code, false);
                }
                let tip = msg!(
                    "Void Forms: a void extrusion, blend, revolve, sweep, swept blend or model by code, made as a solid one is, which cuts the solids before it"
                );
                let r = big_button(ui, Icon::VoidForms, msg!("Void Forms"), false, tip);
                ribbon::choices(ui, &r, false, |ui| {
                    for (label, kind) in [
                        (msg!("Void Extrusion"), FormKind::Extrusion),
                        (msg!("Void Blend"), FormKind::Blend),
                        (msg!("Void Revolve"), FormKind::Revolve),
                        (msg!("Void Sweep"), FormKind::Sweep),
                        (msg!("Void Swept Blend"), FormKind::SweptBlend),
                        (msg!("Void Model by Code"), FormKind::Code),
                    ] {
                        if ui.button(t(label)).clicked() {
                            ed.create_form(kind, true);
                            ui.close();
                        }
                    }
                });
            }),
            _ => {}
        }
        match tab {
            DocTab::Create => {
                // Model and Datum make room first in a narrow window: their last tools are greyed, not in BIMCraft yet. A
                // profile has no Model panel, as Revit's Profile template has none: it is a flat section, never placed.
                let profile = ed.is_flat();
                if !profile {
                    ribbon::yielding(ui, msg!("Model"), |ui| {
                        // A family loaded into this one placed (T6a): in a plan or an elevation, on the view's work plane.
                        let tip = msg!(
                            "Component (CM): an instance of a family loaded into this one, placed by a click in a plan or an elevation"
                        );
                        let can = !adaptive && ed.placeable().next().is_some();
                        if ui
                            .add_enabled_ui(can, |ui| big_button(ui, Icon::Component, "Component", ed.placing.is_some(), tip))
                            .inner
                            .clicked()
                        {
                            ed.component_tool();
                        }
                        if !adaptive && !ed.category.is_paper() {
                            let tip = msg!(
                                "Model Line: straight lines on the view's work plane that every view draws, 3D views too, drawn with the Draw panel's shapes"
                            );
                            if big_button(ui, Icon::Line, msg!("Model Line"), ed.drawing_model_lines(), tip).clicked() {
                                ed.start_model_line_tool();
                            }
                        }
                        later(ui, Icon::ModelText, msg!("Model Text"));
                    });
                }
                // A profile's Create tab is Revit's Profile template's: Detail, Dimension, Text, Datum, Work Plane.
                if profile {
                    dimension_panel(ui, ed);
                    profile_text_panel(ui, ed);
                }
                ribbon::yielding(ui, msg!("Datum"), |ui| {
                    // Drawn in a plan or an elevation of a family that isn't adaptive, as Revit's (F4).
                    let tip = msg!("Reference Plane (RP): a plane drawn by two clicks in a plan or an elevation");
                    let on = ed.views.drawing.is_some() && !ed.views.drawing_line;
                    if ui
                        .add_enabled_ui(ed.editing_2d(), |ui| big_button(ui, Icon::RefPlane, msg!("Reference Plane"), on, tip))
                        .inner
                        .clicked()
                    {
                        ed.reference_plane_tool();
                    }
                    // FE-11: in a family of any category; an adaptive family draws its own in {3D}.
                    let tip = msg!("Reference Line: a line on the view's work plane, drawn by two clicks in a plan or an elevation");
                    let on = ed.views.drawing.is_some() && ed.views.drawing_line;
                    if ui
                        .add_enabled_ui(ed.editing_2d(), |ui| big_button(ui, Icon::ReferenceLine, msg!("Reference Line"), on, tip))
                        .inner
                        .clicked()
                    {
                        ed.reference_line_tool();
                    }
                    later(ui, Icon::Level, "Level");
                });
                // Drawn in a plan or an elevation of a family that isn't adaptive (F7).
                if !adaptive && !profile {
                    dimension_panel(ui, ed);
                }
                // In {3D} too, where Show draws it over the preview.
                if !adaptive {
                    views_work_plane_panel(ui, ed);
                }
                if adaptive {
                    self.form_panel(ui, ed, &lines);
                    self.test_placement_panel(ui, ed);
                }
            }
            DocTab::Annotate => {
                // What an annotation family's plan draws: symbolic lines, arcs, text, labels, dots and regions. A component
                // family keeps the Annotate tab as it was; its symbols are plan marks made in Properties, not drawn here.
                if !adaptive && ed.category.is_paper() {
                    self.paper_detail_panel(ui, ed);
                } else if !adaptive && !ed.is_truss() {
                    // A component family's plan symbols: a line or an arc, text and a dot, made selected so Properties show
                    // their numbers. They are plan marks, not annotation paper.
                    use super::Part;
                    ribbon::panel(ui, msg!("Detail"), |ui| {
                        // The project's Detail Line in the family's plan: the Draw panel's shapes, in the Line Style chosen.
                        let tip = if matches!(ed.views.shown, Some(bimcraft_core::family::views::Which::Elevation(_))) {
                            msg!(
                                "Symbolic Line: lines and arcs on the work plane that the family's elevations draw, not part of its forms (a window's opening lines, a door's panels), drawn with the Draw panel's shapes"
                            )
                        } else {
                            msg!(
                                "Symbolic Line: lines and arcs the family's plans draw, not part of its forms (a door's swing), drawn with the Draw panel's shapes"
                            )
                        };
                        if big_button(ui, Icon::Line, msg!("Symbolic Line"), ed.drawing_lines() && !ed.drawing_model_lines(), tip).clicked()
                        {
                            ed.start_line_tool();
                        }
                        let tip = msg!("Text: a label the family's plans draw");
                        if big_button(ui, Icon::Text, "Text", false, tip).clicked() {
                            ed.add_symbol(Part::Text);
                        }
                        // Find/Replace in the family's text, beside Text; greyed while a form is sketched, as Find leaves it
                        // out then.
                        let tip = msg!("Find/Replace: find words in the family's text, and replace them");
                        let free = ed.sketch.is_none();
                        let find = ui.add_enabled_ui(free, |ui| big_button(ui, Icon::Text, msg!("Find/Replace"), false, tip)).inner;
                        if find.on_disabled_hover_text(t("Finish or cancel the sketch first.")).clicked() {
                            ed.open_find_replace();
                        }
                        let tip = msg!("Dot: a filled circle the family's plans draw");
                        if big_button(ui, Icon::PointElement, msg!("Dot"), false, tip).clicked() {
                            ed.add_symbol(Part::Dot);
                        }
                        // Sketched as closed loops on Ref. Level in a plan; its pattern and colour are its Properties'.
                        let tip = msg!("Filled Region: an area the family's plans fill, under their lines, sketched as closed loops");
                        let on = ed.sketch.as_ref().is_some_and(|s| s.region.is_some());
                        if big_button(ui, Icon::FilledRegion, msg!("Filled Region"), on, tip).clicked()
                            && let Err(e) = ed.region_sketch(None, "")
                        {
                            self.status = Status { text: e, error: true, folders: Vec::new() };
                        }
                    });
                }
            }
            DocTab::Insert => {
                ribbon::panel(ui, msg!("Family"), |ui| {
                    let tip = msg!("Load Family: a family file loaded into this family, to place with Component");
                    if big_button(ui, Icon::LoadFamily, msg!("Load Family"), false, tip).clicked() {
                        ed.ask.load = true;
                    }
                    if big_button(ui, Icon::Save, msg!("Save Family"), false, msg!("Save Family: the family to a file")).clicked() {
                        ed.ask.save = true;
                    }
                    let tip = msg!("Add to Favorites: the family to your Favorites");
                    if big_button(ui, Icon::Favorite, msg!("Add to Favorites"), false, tip).clicked() {
                        ed.ask.favorite = true;
                    }
                });
                ribbon::panel(ui, msg!("Import"), |ui| {
                    // A DXF exploded into the family: a profile's outline or its symbolic lines (drawn where its sweeps are
                    // cut square, never built); any other family's symbolic lines.
                    let tip = if ed.category == bimcraft_core::family::Category::Profile {
                        msg!(
                            "Import CAD: a DXF's layers brought in, each as profile lines (the outline, which builds) or symbolic lines (drawn where a sweep is cut square, never built)"
                        )
                    } else {
                        msg!("Import CAD: a DXF's layers brought in as symbolic lines")
                    };
                    if big_button(ui, Icon::ImportCad, msg!("Import CAD"), false, tip).clicked() {
                        ed.ask.import_cad = Some(false);
                    }
                    later(ui, Icon::Materials, msg!("Image"));
                });
            }
            DocTab::View => {
                // The view shown's Visibility/Graphics, and the window's Thin Lines.
                ribbon::panel(ui, msg!("Graphics"), |ui| {
                    let tip = msg!("Visibility/Graphics: what the view shown draws of each category, for the session");
                    if big_button(ui, Icon::Visibility, msg!("Visibility/Graphics"), self.vg_dialog.is_some(), tip).clicked()
                        && let Some(doc) = self.active_doc()
                    {
                        self.vg_dialog = Some(super::view_graphics::vg_for(doc, ed));
                    }
                    if big_button(ui, Icon::ThinLines, msg!("Thin Lines"), self.thin, msg!("Thin Lines: every line one pixel wide"))
                        .clicked()
                    {
                        self.thin = !self.thin;
                    }
                });
                ribbon::panel(ui, msg!("Windows"), |ui| {
                    if ui
                        .button(t(msg!("Tile Windows")))
                        .on_hover_text(t(msg!("Tile Windows: show this family's open views together")))
                        .clicked()
                    {
                        ed.views.tiled = true;
                    }
                    if ui.button(t(msg!("Tab Windows"))).on_hover_text(t(msg!("Tab Windows: show one family view at a time"))).clicked() {
                        ed.views.tiled = false;
                    }
                    let tip = msg!("Close Inactive Views: keep this view and one view of every other open family");
                    if big_button(ui, Icon::CloseInactive, msg!("Close Inactive Views"), false, tip).clicked() {
                        self.close_inactive_family_views();
                    }
                });
            }
            DocTab::Manage => {
                // FE-19: the project's dialogs, saying they change the project now; Purge Unused on the draft.
                ribbon::panel(ui, msg!("Settings"), |ui| {
                    use super::Manage;
                    let tip = msg!("Object Styles: the project's pens for each category, the family's first; it changes the project now");
                    if big_button(ui, Icon::ObjectStyles, msg!("Object Styles"), self.object_styles_dialog.is_some(), tip).clicked() {
                        ed.ask.manage = Some(Manage::ObjectStyles);
                    }
                    let tip = msg!(
                        "Materials: the project's materials, which the family's forms and parameters name; it changes the project now"
                    );
                    if big_button(ui, Icon::Materials, "Materials", self.materials_dialog.is_some(), tip).clicked() {
                        ed.ask.manage = Some(Manage::Materials);
                    }
                    // Additional Settings, as Revit's family document has them: on the family's own (`own_styles.rs`).
                    let open = self.line_styles_dialog.as_ref().is_some_and(|d| d.family.is_some())
                        || self.fill_patterns_dialog.as_ref().is_some_and(|d| d.family.is_some());
                    let tip = msg!(
                        "Additional Settings: the family's own line styles, line patterns and fill patterns, which it carries into a project"
                    );
                    let r = big_button(ui, Icon::AnnotationSettings, msg!("Additional Settings"), open, tip);
                    ribbon::choices(ui, &r, false, |ui| {
                        ui.set_width(200.0);
                        ui.spacing_mut().item_spacing.y = 0.0;
                        let rows = [
                            (
                                Icon::ThinLines,
                                "Line Styles",
                                msg!("Line Styles: the family's own, the pen, colour and line pattern its lines draw in"),
                                Manage::LineStyles,
                            ),
                            (
                                Icon::LinePatterns,
                                "Line Patterns",
                                msg!("Line Patterns: the family's own dashes, dots and spaces"),
                                Manage::LinePatterns,
                            ),
                            (
                                Icon::FillPatterns,
                                msg!("Fill Patterns"),
                                msg!("Fill Patterns: the family's own, which its fills are hatched with"),
                                Manage::FillPatterns,
                            ),
                        ];
                        for (icon, label, tip, m) in rows {
                            if crate::list_row(ui, icon, label, false, tip).clicked() {
                                ed.ask.manage = Some(m);
                            }
                        }
                    });
                    let tip = msg!("Project Units: the units, rounding and places each kind of value is shown in, the project's");
                    if big_button(ui, Icon::Units, msg!("Project Units"), self.project_units.is_some(), tip).clicked() {
                        self.open_project_units();
                    }
                    let tip = msg!("Snaps: what this family's plans stick to while its symbols are drawn");
                    if big_button(ui, Icon::Snaps, msg!("Snaps"), ed.snaps_open, tip).clicked() {
                        ed.snaps_open = !ed.snaps_open;
                    }
                    let tip = msg!("Purge Unused: take out of the family the parameters and nested families nothing in it uses");
                    if big_button(ui, Icon::Delete, "Purge Unused", ed.purging(), tip).clicked() {
                        ed.ask.manage = Some(Manage::Purge);
                    }
                });
                // Select by ID and IDs of Selection (FE-20), as the project's Manage tab has them.
                super::selection::inquiry_panel(ui, ed);
                // An adaptive family is placed by its points, as Revit's Generic Model Adaptive: made so here, its forms then
                // drawn through its points in the modelling view.
                if !adaptive {
                    ribbon::panel(ui, msg!("Adaptive Component"), |ui| {
                        let tip = msg!(
                            "Make Family Adaptive: its points are placed where each instance is clicked, as Revit's Generic Model Adaptive"
                        );
                        if big_button(ui, Icon::MakeAdaptive, msg!("Make Family Adaptive"), false, tip).clicked() {
                            ed.adaptive = Some(bimcraft_core::adaptive::Definition::default());
                        }
                        let tip = msg!("Four-Point Panel: the family made adaptive, as a panel on four placement points");
                        if big_button(ui, Icon::MakeAdaptive, msg!("Four-Point Panel"), false, tip).clicked() {
                            ed.adaptive = Some(bimcraft_core::adaptive::four_point_panel());
                        }
                    });
                }
            }
            DocTab::Modify | DocTab::Context => {
                if tab == DocTab::Context && drawing {
                    draw_panel(ui, ed);
                    work_plane_panel(ui, ed);
                }
                // Line and Symbolic Line: Line Style and Draw first, as the project's Modify | Place Detail Lines.
                if tab == DocTab::Context && ed.drawing_lines() {
                    self.line_tool_panels(ui, ed);
                }
                // The project's Clipboard panel, for the family's clipboard: done on the next frame, where the window's context
                // reaches the system clipboard. An adaptive family's Paste stays greyed.
                let doc = self.active_doc();
                let mut asked: Option<crate::clipboard::Command> = None;
                ribbon::panel(ui, msg!("Clipboard"), |ui| match doc.filter(|_| !adaptive) {
                    Some(doc) => {
                        let held = self.family_clip.as_ref();
                        let tip = super::clipboard::COPY_TIP;
                        asked = crate::clipboard::panel(ui, ed.pasting(), tip, |c| ed.clipboard_blocked(c, held, doc));
                        ribbon::full_height(ui);
                    }
                    None => later(ui, Icon::Copy, msg!("Paste")),
                });
                if let Some(c) = asked {
                    self.family_clipboard_asked(c);
                }
                let mut modify: Option<super::modify::Tool> = None;
                let form_context = tab == DocTab::Context && ed.selected_form().is_some();
                let modify_tools = |ui: &mut Ui| {
                    let some = !ed.modeller.selection.is_empty();
                    // Align, in a plan or an elevation of a family that isn't adaptive (F7): what is picked second onto what is
                    // picked first, and a padlock that locks them.
                    let align = |ui: &mut Ui, ed: &mut FamilyEditor| {
                        if ed.editing_2d() || ed.aligns_in_3d() {
                            let tip = msg!("Align (AL): pick a reference, then what moves onto it; its padlock locks them");
                            if crate::small_button(ui, Icon::Align, "Align", ed.views.aligning.is_some(), tip).clicked() {
                                ed.align_tool();
                            }
                        } else {
                            later_small(ui, Icon::Align, "Align");
                        }
                    };
                    let delete_tip = msg!("Delete (DE): what is selected, with what depends on it");
                    if !adaptive {
                        // Two rows, as the project's: Align, Offset, the Mirrors, Split and Trim/Extend Single; then Move, Copy,
                        // Rotate, Scale, Array, Trim/Extend to Corner and Multiple, and Delete. Modify's tools act on what is
                        // selected in a plan or an elevation; the sketch's own are greyed outside a sketch, saying why.
                        let [offset, pick, draw, mv, copy, rotate, scale] = super::modify::VIEW_TOOLS;
                        let [single, multiple, split] = super::modify::SKETCH_TOOLS;
                        let mut status = None;
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            crate::clipboard::row(ui, |ui| {
                                align(ui, ed);
                                if let Some(tool) = super::modify::tool_buttons(ui, ed, &[offset, pick, draw, split, single]) {
                                    modify = Some(tool);
                                }
                            });
                            crate::clipboard::row(ui, |ui| {
                                if let Some(tool) = super::modify::tool_buttons(ui, ed, &[mv, copy, rotate, scale]) {
                                    modify = Some(tool);
                                }
                                let tip = msg!(
                                    "Array (AR): copies of the selected symbols, forms or nested families in a row, round a centre or in rows and columns, kept as an array of their group"
                                );
                                let can = !ed.picked_parts().is_empty();
                                if ui.add_enabled_ui(can, |ui| crate::small_button(ui, Icon::Array, "Array", ed.arraying(), tip)).inner.clicked()
                                    && let Err(e) = ed.array_start()
                                {
                                    status = Some(e);
                                }
                                // In a plan, on the symbols' lines (`symbol_edit.rs`).
                                let why = t("Trim/Extend to Corner works on a sketch's lines or a plan's symbols: open the plan, or edit a form's sketch.");
                                let tip = msg!("Trim/Extend to Corner (TR): pick two lines, on the parts to keep");
                                let can = ed.views.shown == Some(bimcraft_core::family::views::Which::Plan);
                                let r = ui
                                    .add_enabled_ui(can, |ui| {
                                        crate::small_button(ui, Icon::Trim, "Trim/Extend to Corner", ed.views.corner.is_some(), tip)
                                    })
                                    .inner
                                    .on_disabled_hover_text(why);
                                if r.clicked() {
                                    ed.corner_start();
                                }
                                if let Some(tool) = super::modify::tool_buttons(ui, ed, &[multiple]) {
                                    modify = Some(tool);
                                }
                                // FE-17: Pin, or Unpin where all that is selected is pinned already: one slot, so the panel keeps its width.
                                let (on, icon, label, tip) = if ed.can_pin(true) || !ed.can_pin(false) {
                                    (true, Icon::Pin, "Pin", msg!("Prevent the selected elements from being moved or deleted."))
                                } else {
                                    (false, Icon::Unpin, "Unpin", msg!("Allow the selected elements to be moved or deleted."))
                                };
                                if ui.add_enabled_ui(ed.can_pin(on), |ui| crate::small_button(ui, icon, label, false, tip)).inner.clicked() {
                                    ed.pin_selected(on);
                                }
                                let r = ui.add_enabled_ui(some || ed.deletable(), |ui| crate::small_button(ui, Icon::Delete, "Delete", false, delete_tip));
                                if r.inner.clicked()
                                    && let Err(e) = ed.delete_selected()
                                {
                                    status = Some(e);
                                }
                            });
                        });
                        if let Some(e) = status {
                            self.status = Status { text: e, error: true, folders: Vec::new() };
                        }
                        ribbon::full_height(ui);
                        return;
                    }
                    align(ui, ed);
                    for (icon, label) in [(Icon::Offset, "Offset"), (Icon::MirrorPick, msg!("Mirror - Pick Axis"))] {
                        later_small(ui, icon, label);
                    }
                    later_small(ui, Icon::MirrorDraw, msg!("Mirror - Draw Axis"));
                    // Move, Copy and Rotate: two clicks in the view.
                    let tool = ed.modeller.tool.clone();
                    let tip = msg!("Move (MV): what is selected, from a point clicked to another");
                    if ui
                        .add_enabled_ui(some, |ui| {
                            crate::small_button(ui, Icon::Move, "Move", matches!(tool, Draw::Move { copy: false, .. }), tip)
                        })
                        .inner
                        .clicked()
                    {
                        ed.modeller.tool = Draw::Move { from: None, copy: false };
                        ed.last_tool = None;
                    }
                    let tip = msg!("Copy (CO): copies of what is selected, from a point clicked to another");
                    if ui
                        .add_enabled_ui(some, |ui| {
                            crate::small_button(ui, Icon::Copy, "Copy", matches!(tool, Draw::Move { copy: true, .. }), tip)
                        })
                        .inner
                        .clicked()
                    {
                        ed.modeller.tool = Draw::Move { from: None, copy: true };
                        ed.last_tool = None;
                    }
                    let tip = msg!("Rotate (RO): what is selected, about its centre, by the angle between two clicks");
                    if ui
                        .add_enabled_ui(some, |ui| {
                            crate::small_button(ui, Icon::Rotate, "Rotate", matches!(tool, Draw::Rotate { .. }), tip)
                        })
                        .inner
                        .clicked()
                        && let Some(d) = ed.adaptive.as_ref()
                        && let Some(centre) = adaptive_view::selection_centre(d, &ed.modeller, &values)
                    {
                        ed.modeller.tool = Draw::Rotate { centre, start: None };
                        ed.last_tool = None;
                    }
                    // FE-17: Pin, or Unpin where all that is selected is pinned already: one slot, so the panel keeps its width.
                    let (on, icon, label, tip) = if ed.can_pin(true) || !ed.can_pin(false) {
                        (true, Icon::Pin, "Pin", msg!("Prevent the selected elements from being moved or deleted."))
                    } else {
                        (false, Icon::Unpin, "Unpin", msg!("Allow the selected elements to be moved or deleted."))
                    };
                    if ui.add_enabled_ui(ed.can_pin(on), |ui| crate::small_button(ui, icon, label, false, tip)).inner.clicked() {
                        ed.pin_selected(on);
                    }
                    if ui
                        .add_enabled_ui(some || ed.deletable(), |ui| crate::small_button(ui, Icon::Delete, "Delete", false, delete_tip))
                        .inner
                        .clicked()
                        && let Err(e) = ed.delete_selected()
                    {
                        self.status = Status { text: e, error: true, folders: Vec::new() };
                    }
                    // Small buttons only, in one row: the panel keeps the ribbon's height, its name on the others' baseline.
                    ribbon::full_height(ui);
                };
                if form_context {
                    // Give the selected form's Work Plane and Mode panels room before folding either.
                    ribbon::yielding(ui, msg!("Modify"), modify_tools);
                } else {
                    ribbon::panel(ui, msg!("Modify"), modify_tools);
                }
                // Create Group, and the group selected or edited (`groups.rs`).
                if !adaptive && ed.sketch.is_none() {
                    self.family_group_panels(ui, ed);
                }
                if let Some(tool) = modify {
                    match ed.modify_tool_on(tool) {
                        Ok(()) => self.status = Status::default(),
                        Err(e) => self.status = Status { text: e, error: true, folders: Vec::new() },
                    }
                }
                ribbon::panel(ui, msg!("Measure"), |ui| {
                    // Measure, in a plan or an elevation of a family that isn't adaptive.
                    let tip = msg!("Measure: click two points; the ruler reads its length, its angle and its parts");
                    if ed.editing_2d() && ed.sketch.is_none() {
                        if big_button(ui, Icon::Measure, msg!("Measure"), ed.measuring(), tip).clicked() {
                            ed.measure_tool();
                        }
                    } else if adaptive {
                        later(ui, Icon::Measure, msg!("Measure"));
                    } else {
                        // Greyed in {3D} and while a form is sketched, saying where it works, as the Modify tools do.
                        ui.add_enabled_ui(false, |ui| big_button(ui, Icon::Measure, msg!("Measure"), false, tip))
                            .inner
                            .on_disabled_hover_text(t("Measure works in a plan or an elevation, not while a form is sketched."));
                    }
                });
                // Keep all three Geometry menus in the same ribbon panel.
                let mut painting: Option<bool> = None;
                let mut cutting: Option<super::cutting::CutTool> = None;
                // A profile's lines are never solids, so there is nothing to cut, join or paint.
                let solids = !ed.is_flat();
                if solids {
                    ribbon::panel(ui, msg!("Geometry"), |ui| {
                        use super::cutting::CutTool;
                        let why = ed.cutting_blocked();
                        let hand = ed.views.cutting.map(|c| c.mode);
                        let cut = [(CutTool::Cut, msg!("Cut Geometry")), (CutTool::Uncut, msg!("Uncut Geometry"))];
                        let join = [
                            (CutTool::Join, msg!("Join Geometry")),
                            (CutTool::Switch, msg!("Switch Join Order")),
                            (CutTool::Unjoin, msg!("Unjoin Geometry")),
                        ];
                        let groups = [
                            (
                                cut.as_slice(),
                                (Icon::CutGeometry, "Cut"),
                                msg!("Cut Geometry (GU): pick a form, then the form or void that cuts it; Uncut Geometry takes a cut back"),
                            ),
                            (
                                join.as_slice(),
                                (Icon::JoinGeometry, "Join Geometry"),
                                msg!(
                                    "Join Geometry (JO): pick a solid form, then another that cuts it where they overlap; Switch Join Order flips which cuts which, and Unjoin Geometry takes the join back"
                                ),
                            ),
                        ];
                        for (tools, (icon, label), tip) in groups {
                            let active = hand.filter(|m| tools.iter().any(|(t, _)| t == m));
                            let icon = match active {
                                Some(CutTool::Uncut) => Icon::UncutGeometry,
                                Some(CutTool::Switch) => Icon::SwitchJoinOrder,
                                Some(CutTool::Unjoin) => Icon::UnjoinGeometry,
                                _ => icon,
                            };
                            let r = ui.add_enabled_ui(why.is_none(), |ui| crate::small_button(ui, icon, label, active.is_some(), tip));
                            let button = match why.as_deref() {
                                Some(why) => r.inner.on_disabled_hover_text(why),
                                None => r.inner,
                            };
                            ribbon::choices(ui, &button, false, |ui| {
                                for (mode, name) in tools {
                                    if ui.button(t(name)).clicked() {
                                        cutting = Some(*mode);
                                        ui.close();
                                    }
                                }
                            });
                        }
                        if !adaptive {
                            let ready = ed.paint_ready();
                            let icon = if ed.views.painting == Some(true) { Icon::Unpaint } else { Icon::Paint };
                            let tip = msg!("Paint (PT): lay a material, and its texture, over the face you click in the 3D view");
                            let button =
                                ui.add_enabled_ui(ready, |ui| big_button(ui, icon, "Paint", ed.views.painting.is_some(), tip)).inner;
                            ribbon::choices(ui, &button, false, |ui| {
                                for (remove, name) in [(false, msg!("Paint")), (true, msg!("Remove Paint"))] {
                                    if ui.button(t(name)).clicked() {
                                        painting = Some(remove);
                                    }
                                }
                            });
                        }
                    });
                }
                if let Some(mode) = cutting {
                    match ed.cutting_tool(mode) {
                        Ok(()) => self.status = Status::default(),
                        Err(e) => self.status = Status { text: e, error: true, folders: Vec::new() },
                    }
                }
                if let Some(remove) = painting {
                    ed.paint_tool(remove);
                    self.status = Status::default();
                }
                if tab == DocTab::Context {
                    if let Some(i) = ed.selected_nested() {
                        self.nested_mode_panel(ui, ed, i);
                    }
                    // F7d: a reference line or a plane of the family's own turns about a point it is pinned to.
                    if ed.editing_2d() && ed.pivot_candidate().is_some() {
                        ribbon::panel(ui, msg!("Rotation"), |ui| {
                            let tip = msg!(
                                "Pivot: click the point it turns about (where two planes cross, a line's end, a point of a sketch, or anywhere); its Swing Angle turns it"
                            );
                            if big_button(ui, Icon::Rotate, msg!("Pivot"), ed.views.pivoting.is_some(), tip).clicked() {
                                ed.pivot_tool();
                            }
                            let pivoted = ed.pivot_candidate().filter(|g| ed.draft_pivot(*g).is_some());
                            let tip = msg!("Remove Pivot: it stops turning and stays where it is drawn");
                            if ui
                                .add_enabled_ui(pivoted.is_some(), |ui| big_button(ui, Icon::Delete, msg!("Remove Pivot"), false, tip))
                                .inner
                                .clicked()
                                && let Some(g) = pivoted
                            {
                                ed.remove_pivot(g);
                            }
                        });
                    }
                    // A profile's outline is lines on Ref. Level: Modify | Lines below, with no work plane and no extrusion.
                    if let Some(i) = ed.selected_form()
                        && ed.category != bimcraft_core::family::Category::Profile
                    {
                        self.form_work_plane_panel(ui, ed, i);
                        self.form_mode_panel(ui, ed, i);
                        visibility_panel(ui, ed, super::visibility::Target::Form(i));
                    }
                    super::truss::webs_kind_panel(ui, ed);
                    // A profile's lines: their Subcategory and Convert Lines, as Revit's Modify | Lines.
                    let base = Arc::clone(&self.session.model);
                    if ed.category == bimcraft_core::family::Category::Profile
                        && let Some(done) = profile_lines_panels(ui, ed, &base)
                    {
                        self.status = match done {
                            Ok((symbolic, profile)) => Status {
                                text: tf(
                                    "Convert Lines: {} made symbolic profile lines, {} made profile lines",
                                    &[&symbolic.to_string(), &profile.to_string()],
                                ),
                                error: false,
                                folders: Vec::new(),
                            },
                            Err(e) => Status { text: e, error: true, folders: Vec::new() },
                        };
                    }
                    if let Some(i) = ed.selected_nested() {
                        visibility_panel(ui, ed, super::visibility::Target::Nested(i));
                    }
                    // Symbolic lines selected: sketched again, together. Not while the line tool draws, whose shapes need the room.
                    if !ed.drawing_lines() && !ed.is_truss() && !ed.selected_linework().is_empty() {
                        let selected = ed.selected_linework();
                        let (mut edit, mut join) = (false, false);
                        ribbon::panel(ui, msg!("Mode"), |ui| {
                            let tip = msg!("Edit Lines: sketch them again, with every shape, their handles and Trim/Extend");
                            edit = big_button(ui, Icon::Line, msg!("Edit Lines"), false, tip).clicked();
                            if selected.len() > 1 {
                                let tip = msg!(
                                    "Join into Polyline: make those that meet end to end polylines, each one symbol, where they look the same joined"
                                );
                                join = big_button(ui, Icon::JoinPolyline, msg!("Join into Polyline"), false, tip).clicked();
                            }
                        });
                        if edit && let Err(e) = ed.edit_linework() {
                            self.status = Status { text: e, error: true, folders: Vec::new() };
                        }
                        if join {
                            self.status = join_lines(ed, &selected, &self.session.model);
                        }
                    }
                    // A fill's rings sketched again.
                    let fill = |i: &usize| ed.symbols.get(*i).is_some_and(|y| y.part == super::Part::Fill);
                    if let Some(i) = ed.selected_symbol().filter(fill) {
                        let mut edit = false;
                        ribbon::panel(ui, msg!("Mode"), |ui| {
                            let tip = "Edit Boundary: sketch its outline and holes again";
                            edit = big_button(ui, Icon::Line, "Edit Boundary", false, tip).clicked();
                        });
                        if edit && let Err(e) = ed.region_sketch(Some(i), "") {
                            self.status = Status { text: e, error: true, folders: Vec::new() };
                        }
                    }
                    if !lines.is_empty() {
                        self.form_panel(ui, ed, &lines);
                    }
                    if !points.is_empty() {
                        ribbon::panel(ui, msg!("Adaptive Component"), |ui| {
                            let tip = msg!(
                                "Make Adaptive: the points selected become placement points, numbered in the order selected; adaptive already, they go back to reference points"
                            );
                            if big_button(ui, Icon::MakeAdaptive, msg!("Make Adaptive"), false, tip).clicked()
                                && let Some(d) = ed.adaptive.as_mut()
                            {
                                adaptive_view::make_adaptive(d, &points);
                            }
                        });
                    }
                }
            }
        }
        // Where the family joins a system (#269), as Revit's Connectors panel, before Family Editor, in every category's family:
        // each placed at the family's origin and selected, its place and what it carries typed in Properties.
        // A profile joins no system: it is only lines, swept.
        if tab == DocTab::Create && ed.adaptive.is_none() && !ed.is_flat() {
            connectors_panel(ui, ed);
        }
        // What turns its instances over in a project: a 2D family has no arrows, nor one its points place.
        if tab == DocTab::Annotate && ed.adaptive.is_none() && !ed.category.is_paper() && !ed.is_flat() {
            control_panel(ui, ed);
        }
        let into_host = ed.into_host;
        // Kept whole while the tab makes room, as Revit's: the family's way back into the project stays in sight.
        ribbon::kept(ui, msg!("Family Editor"), |ui| {
            // Opened from a family it is nested in, it loads back into that one (T6a), as Revit's does into the open family.
            let (load, tip) = if into_host {
                (msg!("Load into Family"), msg!("Load into Family: the family it is nested in takes it as it is here, and it stays open"))
            } else {
                (
                    msg!("Load into Project"),
                    msg!("Load into Project: the project takes the family as it is here, and the family stays open"),
                )
            };
            if big_button(ui, Icon::LoadIntoProject, load, false, tip).clicked() {
                ed.ask.apply = true;
            }
            let (load, tip) = if into_host {
                (msg!("Load into Family and Close"), msg!("Load into Family and Close: the family it is nested in takes it, and it closes"))
            } else {
                (
                    msg!("Load into Project and Close"),
                    msg!("Load into Project and Close: the project takes the family, and the family closes"),
                )
            };
            if big_button(ui, Icon::LoadIntoProjectClose, load, false, tip).clicked() {
                ed.ask.ok = true;
            }
        });
    }

    /// Revit's Select and Properties panels, which Create, Modify and the contextual tab begin with.
    fn select_and_properties(&mut self, ui: &mut Ui, ed: &mut FamilyEditor) {
        ribbon::panel(ui, msg!("Select"), |ui| {
            let tip = msg!("Modify (MD): select elements");
            if big_button(ui, Icon::Modify, "Modify", ed.modeller.tool == Draw::Modify && ed.views.drawing.is_none(), tip).clicked() {
                ed.modify_tool();
            }
            // Filter, while several are selected (FE-20): on Modify | Multi-Select.
            super::selection::filter_button(ui, ed);
        });
        let shown = self.docking.shown(Palette::Properties);
        ribbon::panel(ui, msg!("Properties"), |ui| {
            if big_button(ui, Icon::Properties, "Properties", shown, msg!("Properties (PP): show or hide the palette")).clicked() {
                self.show_palette(Palette::Properties, !shown);
            }
            let tip = msg!("Family Category and Parameters: the family's name and category");
            if big_button(ui, Icon::Parameters, msg!("Family Category and Parameters"), ed.dialog == Some(DocDialog::Category), tip)
                .clicked()
            {
                ed.dialog = Some(DocDialog::Category);
            }
            let tip = msg!("Family Types: the family's parameters, their formulas, and its types");
            if big_button(ui, Icon::FamilyTypes, msg!("Family Types"), ed.dialog == Some(DocDialog::Types), tip).clicked() {
                ed.dialog = Some(DocDialog::Types);
            }
        });
    }

    /// BIMCraft's own Test Placement panel: replaying the instance the family was opened from, capturing the project's
    /// selection, giving the test placement to an instance or placing a new one.
    fn test_placement_panel(&mut self, ui: &mut Ui, ed: &mut FamilyEditor) {
        let sources = !self.capture_sources().is_empty();
        let source = ed.source;
        let mut replay = false;
        ribbon::panel(ui, msg!("Test Placement"), |ui| {
            if source.is_some() {
                let tip = msg!(
                    "Replay Instance: the family takes the placement, type and parameters of the instance it was opened from, to see it as it is or to model from it"
                );
                replay = big_button(ui, Icon::Component, msg!("Replay Instance"), ed.replaying().is_some(), tip).clicked();
            }
            let tip = msg!("Capture Placement: the adaptive instances selected in the project give their points as the test placement");
            if ui.add_enabled_ui(sources, |ui| big_button(ui, Icon::PickFaces, msg!("Capture Placement"), false, tip)).inner.clicked() {
                ed.ask.capture = true;
            }
            if ed.replaying().is_some() {
                let tip = msg!("Apply to Instance: the instance the family was opened on takes the test placement");
                if big_button(ui, Icon::Check, msg!("Apply to Instance"), false, tip).clicked() {
                    ed.ask.apply_placement = true;
                }
            }
            let tip = msg!("Place Instance: a new instance of the family on the test placement, in the project");
            if big_button(ui, Icon::Component, msg!("Place Instance"), false, tip).clicked() {
                ed.ask.place = true;
            }
        });
        if replay {
            let model = Arc::clone(&self.session.model);
            ed.replay_from(&model);
        }
    }

    /// Revit's Form panel: Create Form, a solid or a void of the lines selected.
    fn form_panel(&mut self, ui: &mut Ui, ed: &mut FamilyEditor, lines: &[String]) {
        let mut made = None;
        ribbon::panel(ui, msg!("Form"), |ui| {
            let tip = msg!("Create Form: a solid or a void of the lines selected: one closed profile extruded, two or more lofted");
            let r = ui.add_enabled_ui(!lines.is_empty(), |ui| big_button(ui, Icon::CreateForm, msg!("Create Form"), false, tip)).inner;
            ribbon::choices(ui, &r, false, |ui| {
                if ui.button(t("Solid Form")).clicked() {
                    made = Some(false);
                    ui.close();
                }
                if ui.button(t("Void Form")).clicked() {
                    made = Some(true);
                    ui.close();
                }
            });
        });
        if let Some(void) = made
            && let Some(d) = ed.adaptive.as_mut()
            && let Err(e) = adaptive_view::create_form(d, &mut ed.modeller, lines, void)
        {
            self.status = Status { text: e, error: true, folders: Vec::new() };
        }
    }

    /// A 2D family's Detail panel, on its Create tab: Line, Text, Label, Dot, Filled Region and Masking Region, what its plan
    /// draws.
    fn paper_detail_panel(&mut self, ui: &mut Ui, ed: &mut FamilyEditor) {
        use super::views::SymbolKind;
        ribbon::panel(ui, msg!("Detail"), |ui| {
            let drawing = ed.views.symbol.as_ref().map(|d| d.kind);
            // The project's Detail Line: the Draw panel's shapes, each made as its points are clicked.
            let tip = msg!("Line: lines and arcs drawn with the Draw panel's shapes, in the Line Style chosen");
            if big_button(ui, Icon::Line, msg!("Line"), drawing == Some(SymbolKind::Lines), tip).clicked() {
                ed.start_line_tool();
            }
            let tip = msg!("Text: click where plain text goes, then type it in Properties");
            if big_button(ui, Icon::Text, "Text", drawing == Some(SymbolKind::Text), tip).clicked() {
                ed.start_symbol_draw(SymbolKind::Text);
            }
            let tip = msg!("Label: click where a label reading a parameter goes");
            if big_button(ui, Icon::Tag, msg!("Label"), drawing == Some(SymbolKind::Label), tip).clicked() {
                ed.start_symbol_draw(SymbolKind::Label);
            }
            let tip = msg!("Dot: click where a filled circle goes");
            if big_button(ui, Icon::PointElement, msg!("Dot"), drawing == Some(SymbolKind::Dot), tip).clicked() {
                ed.start_symbol_draw(SymbolKind::Dot);
            }
            // The project's sketched regions: closed loops drawn with the Draw panel, Finish making them one.
            let tip = msg!("Filled Region: sketch its outline and holes as closed loops, then Finish");
            if big_button(ui, Icon::FilledRegion, msg!("Filled Region"), false, tip).clicked()
                && let Err(e) = ed.region_sketch(None, "")
            {
                self.status = Status { text: e, error: true, folders: Vec::new() };
            }
            let tip = msg!("Masking Region: a region that hides what is under it, sketched as closed loops");
            if big_button(ui, Icon::MaskingRegion, msg!("Masking Region"), false, tip).clicked()
                && let Err(e) = ed.region_sketch(None, bimcraft_core::fills::MASKING)
            {
                self.status = Status { text: e, error: true, folders: Vec::new() };
            }
            // The one thing only a sheet's title block can say.
            if ed.category == bimcraft_core::family::Category::TitleBlock {
                let on = matches!(drawing, Some(SymbolKind::Revisions(_)));
                let tip = msg!(
                    "Revision Table: click where its corner stands; on a sheet it lists that sheet's revisions, and grows up or down from there"
                );
                if big_button(ui, Icon::RevisionCloud, msg!("Revision Table"), on, tip).clicked() {
                    ed.start_symbol_draw(SymbolKind::Revisions(self.session.model.units));
                }
            }
        });
    }

    /// The family document's Properties palette: what is selected in its view, with Revit's groups, or the family itself; for a
    /// family that isn't adaptive, the family and its forms and symbols.
    pub(crate) fn family_properties(&mut self, ui: &mut Ui) {
        let Some(mut ed) = self.take_family() else { return };
        // A form being sketched: what it will be.
        if ed.sketching() {
            self.form_sketch_properties(ui, &mut ed);
            self.put_family(ed);
            return;
        }
        let values = ed.values();
        let category = category_label(ed.category);
        let selected = ed.modeller.selection.clone();
        let params = ed.parameter_kinds();
        // A group selected: its type's name, and the Number of the array of it.
        if ed.adaptive.is_none()
            && let Some(g) = ed.picked_group()
        {
            let format = crate::properties::Format::of(&self.session.model, self.show_units);
            if let Some(e) = ui.push_id("family-group", |ui| ed.group_properties(ui, g, &format)).inner {
                self.status = Status { text: e, error: true, folders: Vec::new() };
            }
            // One 3D part arrayed alone: its own rows too, under a header closed to begin with.
            let part = match (ed.selected_form(), ed.selected_nested()) {
                (Some(i), _) => ed.forms.get(i).map(|f| f.describe()),
                (_, Some(i)) => ed.nested_instances.get(i).map(|n| n.family.clone()),
                _ => None,
            };
            if let Some(name) = part {
                ui.add_space(6.0);
                let id = UiId::unique("family-array-part");
                let open = ui.ctx().data(|w| w.get_temp::<bool>(id)).unwrap_or(false);
                if group_header(ui, &tf("Part: {}", &[&name]), open) {
                    ui.ctx().data_mut(|w| w.insert_temp(id, !open));
                }
                if open && let Some(i) = ed.selected_form() {
                    self.form_properties(ui, &mut ed, i);
                } else if open && let Some(i) = ed.selected_nested() {
                    self.nested_properties(ui, &mut ed, i);
                }
            }
            self.put_family(ed);
            return;
        }
        // A profile's lines, its outline among them or several at once: Revit's Lines, by their Subcategory.
        if let Some(lines) = ed.lines_selected()
            && (lines.outline.is_some() || lines.symbols.len() > 1)
        {
            profile_lines_properties(ui, &mut ed, &lines);
            self.put_family(ed);
            return;
        }
        // Several selected (FE-1): how many, and none of their rows.
        if ed.adaptive.is_none() && ed.selection.len() > 1 {
            selector(ui, Icon::Modify, &tf("Multi-Select ({})", &[&ed.selection.len().to_string()]));
            self.put_family(ed);
            return;
        }
        // A reference line selected (F7d): its pivot.
        if let Some(g) = ed.selected_line() {
            let i = ed.lines.iter().position(|l| l.guid == g).unwrap_or_default();
            selector(ui, Icon::ReferenceLine, &tf("Reference Line {}", &[&(i + 1).to_string()]));
            ui.add_space(6.0);
            if let Some(e) = ed.pivot_properties(ui, g, self.session.model.units) {
                self.status = Status { text: e, error: true, folders: Vec::new() };
            }
            self.put_family(ed);
            return;
        }
        // A model line selected: the plane it is on, how long it is and its subcategory.
        if let Some(g) = ed.selected_model_line() {
            let i = ed.model_lines.iter().position(|l| l.guid == g).unwrap_or_default();
            selector(ui, Icon::Line, &tf("Model Line {}", &[&(i + 1).to_string()]));
            ui.add_space(6.0);
            ed.model_line_properties(ui, i, self.session.model.units);
            self.put_family(ed);
            return;
        }
        // A reference plane selected in a plan or an elevation: its name, and its pivot (F7d).
        if let Some(g) = ed.selected_plane() {
            // A column's two levels; its top one is its own.
            let level = ed.category == bimcraft_core::family::Category::Column && ed.planes.iter().any(|p| p.guid == g && p.level);
            let top = level && g != bimcraft_core::family::REF_LEVEL;
            let (icon, what) = if level { (Icon::Level, t("Level")) } else { (Icon::RefPlane, t("Reference Plane")) };
            selector(ui, icon, what);
            ui.add_space(6.0);
            if let Some(p) = ed.planes.iter_mut().find(|p| p.guid == g) {
                let datum = p.datum();
                group(ui, msg!("Identity Data"), |ui| {
                    let l = ui.label(t("Name"));
                    if datum {
                        ui.label(if level { t("Base Level") } else { t(&p.name) }).labelled_by(l.id);
                    } else {
                        ui.add(TextEdit::singleline(&mut p.name).desired_width(f32::INFINITY)).labelled_by(l.id);
                    }
                    ui.end_row();
                });
                // A column's top level lies flat: it is never turned, nor the family's origin.
                if !datum
                    && !top
                    && let Some(e) = ed.pivot_properties(ui, g, self.session.model.units)
                {
                    self.status = Status { text: e, error: true, folders: Vec::new() };
                }
            }
            // Defines Origin (O1): where the planes ticked cross is the insertion point the family is placed by. Ticked on one
            // plane, the other of its direction lets go; a datum ticked stays so until another plane takes it. An adaptive family
            // has no insertion point.
            if ed.adaptive.is_none()
                && !top
                && let Some(p) = ed.planes.iter().find(|p| p.guid == g)
            {
                let (mut on, square, datum) = (p.defines_origin, p.direction().is_some(), p.datum());
                let mut changed = false;
                group(ui, msg!("Other"), |ui| {
                    let l = ui.label(t("Defines Origin"));
                    let enabled = square && !(datum && on);
                    let r = ui.add_enabled(enabled, egui::Checkbox::without_text(&mut on)).labelled_by(l.id);
                    r.widget_info(|| WidgetInfo::selected(Role::CheckBox, enabled, on, t("Defines Origin")));
                    changed = r.changed();
                    ui.end_row();
                });
                if changed {
                    ed.define_origin(g, on);
                }
            }
            self.put_family(ed);
            return;
        }
        // A nested instance selected: its type, where it stands and its family's parameters (T6a).
        if let Some(i) = ed.selected_nested() {
            let what = ed.shown_type(i).unwrap_or_default();
            selector(ui, Icon::Component, &what);
            ui.add_space(6.0);
            self.nested_properties(ui, &mut ed, i);
            self.put_family(ed);
            return;
        }
        // A form selected: its own Properties, as Revit's show only what is selected.
        if let Some(i) = ed.selected_form() {
            selector(ui, ed.forms[i].icon(), &ed.forms[i].describe());
            ui.add_space(6.0);
            self.form_properties(ui, &mut ed, i);
            self.put_family(ed);
            return;
        }
        // A symbol selected: its own rows.
        if let Some(i) = ed.selected_symbol() {
            if ed.is_web(i) {
                selector(ui, Icon::Line, &ed.symbol_name(i));
                ui.add_space(6.0);
                ed.web_properties(ui, i);
                self.put_family(ed);
                return;
            }
            // An annotation's text or label: its Type Selector and Edit Type, as a note's in a project.
            if ed.category.is_paper() && ed.symbols.get(i).is_some_and(|y| y.part.lettered()) {
                self.text_type_head(ui, &mut ed, i);
            } else if ed.symbols.get(i).is_some_and(|y| y.part == Part::Fill) {
                let guid = ed.symbols[i].ident.1;
                self.region_type_head(ui, &mut ed, super::own_styles::RegionSubject::Symbol(guid));
            } else {
                selector(ui, Icon::Line, &ed.symbol_name(i));
            }
            ui.add_space(6.0);
            let choices = super::StyleChoices::of(&ed.styles, &self.session.model);
            if ed.symbols.get(i).is_some_and(|y| y.part == Part::Revisions) {
                super::revision_table::properties(&mut ed, ui, i, &choices, self.session.model.units);
            } else {
                super::symbol_properties(&mut ed, ui, i, &choices);
            }
            self.put_family(ed);
            return;
        }
        // A connector selected (#269): its own rows, as Revit's Connector Element shows them.
        if let Some(i) = ed.selected_connector() {
            let icon = if ed.connectors[i].kind() == bimcraft_core::family::ConnectorKind::Pipe { Icon::Pipe } else { Icon::Device };
            selector(ui, icon, t(super::connectors::kind_name(ed.connectors[i].kind())));
            ui.add_space(6.0);
            super::connectors::connector_properties(&mut ed, ui, i);
            self.put_family(ed);
            return;
        }
        // Nothing selected: the family's own, as Revit's Properties show them (Identity Data, then Family Category and
        // Parameters' Other). Its forms, symbols and connectors are in the Project Browser, made on the Create tab.
        if ed.adaptive.is_none() {
            selector(ui, Icon::FamilyEditor, &tf("Family: {}", &[&category]));
            ui.add_space(6.0);
            identity(ui, &mut ed.name, &category);
            ui.add_space(6.0);
            other(ui, &mut ed, self.session.model.units);
            self.put_family(ed);
            return;
        }
        if let Some(d) = ed.adaptive.as_ref() {
            // The type selector's place: what is selected, as Revit names it, or the family.
            let (what, icon) = match selected.as_slice() {
                [] => (tf("Family: {}", &[&category]), Icon::FamilyEditor),
                [id] => match d.point_type(id) {
                    Some(PointType::Placement) => (t("Adaptive Point").to_string(), Icon::MakeAdaptive),
                    Some(PointType::ShapeHandle) => (t("Shape Handle Point").to_string(), Icon::MakeAdaptive),
                    Some(PointType::Reference) => (t("Reference Point").to_string(), Icon::PointElement),
                    None if d.nodes.iter().any(|n| &n.id == id && n.is_form()) => (t("Form").to_string(), Icon::CreateForm),
                    None => (t("Reference Line").to_string(), Icon::ReferenceLine),
                },
                many => (tf("Multi-Select ({})", &[&many.len().to_string()]), Icon::Modify),
            };
            selector(ui, icon, &what);
            ui.add_space(6.0);
            if selected.is_empty() {
                identity(ui, &mut ed.name, &category);
                if let Some(id) = ed.replay {
                    ui.label(
                        RichText::new(tf("Replaying instance {} with its exact parameters and placement", &[&id.to_string()]))
                            .color(pal().muted),
                    );
                }
                other(ui, &mut ed, self.session.model.units);
            }
        }
        if let Some(d) = ed.adaptive.as_mut() {
            let mut delete = Vec::new();
            for id in &selected {
                ui.push_id(id, |ui| {
                    let planes = bimcraft_core::family::Planes { planes: &ed.planes, lines: &ed.lines };
                    if let Some(a) = crate::adaptive_editor::point_properties(ui, d, planes, id, &values, &params) {
                        ed.associating = Some(a);
                    }
                    if let Some(node) = d.nodes.iter_mut().find(|n| &n.id == id) {
                        let open = ui.ctx().data(|w| w.get_temp::<bool>(UiId::unique("family-relationship"))).unwrap_or(true);
                        if group_header(ui, t("Relationship"), open) {
                            ui.ctx().data_mut(|w| w.insert_temp(UiId::unique("family-relationship"), !open));
                        }
                        if open {
                            Frame::new().inner_margin(Margin { left: 8, right: 4, top: 4, bottom: 4 }).show(ui, |ui| {
                                let (deleted, asked) = crate::adaptive_editor::node_properties(ui, node, &values, &params);
                                if deleted {
                                    delete.push(id.clone());
                                }
                                if asked.is_some() {
                                    ed.associating = asked;
                                }
                            });
                        }
                    }
                });
            }
            if !delete.is_empty() {
                d.remove(&delete);
                ed.modeller.selection.retain(|id| !delete.contains(id));
            }
            ui.add_space(8.0);
            crate::adaptive_editor::diagnostics(ui, &d.evaluate(&values, &d.preview));
        }
        if let Some(p) = ed.problem() {
            ui.label(RichText::new(p).color(pal().error));
        }
        if let Some(a) = ui
            .collapsing(t("All elements and the test placement"), |ui| crate::adaptive_editor::show(ui, &mut ed.adaptive, &values, &params))
            .body_returned
            .flatten()
        {
            ed.associating = Some(a);
        }
        self.put_family(ed);
    }

    /// The family document's Project Browser: its views, as a family template has them, and the forms and plan symbols of a
    /// family that isn't adaptive. A click selects one, so Properties show it; its right-click menu has Select, Delete, and for a
    /// form Move Up and Move Down (the order says which forms a void cuts: those listed above it) and Edit Extrusion and the like.
    pub(crate) fn family_browser(&mut self, ui: &mut Ui) {
        /// What a row of Forms or Symbols asked for, done once the browser is drawn.
        enum Asked {
            Form(usize),
            Symbol(usize),
            Symbols(Vec<usize>),
            Move(usize, isize),
            Join,
            Connector(usize),
            Delete(Picked),
            Edit(usize),
        }
        // What is selected, each row of it lit: one, or several (FE-1).
        let chosen = self.active_family().map(|ed| ed.selection.items().to_vec()).unwrap_or_default();
        let picked = |p: super::select_box::Picked| chosen.contains(&p);
        let connectors: Vec<String> = match self.active_family() {
            Some(ed) if ed.adaptive.is_none() => (0..ed.connectors.len()).map(|i| ed.connector_name(i)).collect(),
            _ => Vec::new(),
        };
        type Row = (String, bool, &'static str);
        // Its symbols by line style (or region type, text, label, dot), each entry's symbols by place and name.
        let symbols: Vec<(String, Vec<(usize, String)>)> = match self.active_family() {
            Some(ed) if ed.adaptive.is_none() => ed
                .symbol_groups()
                .into_iter()
                .map(|(key, places)| (key, places.into_iter().map(|i| (i, ed.symbol_name(i))).collect()))
                .collect(),
            _ => Vec::new(),
        };
        let forms: Vec<Row> = match self.active_family() {
            Some(ed) if ed.adaptive.is_none() => ed
                .forms
                .iter()
                .enumerate()
                .map(|(i, f)| {
                    let edit = if ed.category == Category::Profile {
                        msg!("Edit Lines")
                    } else {
                        f.form().map(|x| super::extrusion::edit_label(x.kind())).unwrap_or(msg!("Edit Extrusion"))
                    };
                    // A profile's outline is edited as its twin's one form: named as what it is.
                    let name = if ed.category == Category::Profile { t("Outline").to_string() } else { f.describe() };
                    (format!("{}. {}", i + 1, name), f.mesh(), edit)
                })
                .collect(),
            _ => Vec::new(),
        };
        // A profile is lines: its outline and its symbolic lines, named so, never forms and symbols.
        let profile = self.active_family().is_some_and(|ed| ed.category == bimcraft_core::family::Category::Profile);
        // Its notes (a template's) are text, not lines: named so when it has them.
        let (texts, all) =
            self.active_family().map_or((0, 0), |ed| (ed.symbols.iter().filter(|s| s.part == super::Part::Text).count(), ed.symbols.len()));
        let truss = self.active_family().is_some_and(FamilyEditor::is_truss);
        // How many there are of the most a family holds, which a drawing of many short lines comes to.
        let most = self.active_family().map_or(0, |ed| ed.most_symbols());
        let symbols_heading = match (profile, texts) {
            (false, _) if truss => t("Webs"),
            (false, _) => t("Symbols"),
            (true, 0) => t("Symbolic Profile Lines"),
            (true, n) if n == all => t("Text"),
            (true, _) => t("Symbolic Profile Lines and Text"),
        };
        let forms_heading = if profile { t("Profile Lines") } else { t("Forms") };
        let mut asked = None;
        ScrollArea::vertical().id_salt("family-browser").auto_shrink([false, false]).show(ui, |ui| {
            Frame::new().inner_margin(8.0).show(ui, |ui| {
                egui::CollapsingHeader::new(t("Views (all)")).id_salt("family-views").default_open(true).show(ui, |ui| {
                    use bimcraft_core::family::views::{Side, Which};
                    let elevations: Vec<(Option<Which>, &str)> = Side::ALL.iter().map(|s| (Some(Which::Elevation(*s)), s.name())).collect();
                    type Entries<'a> = Vec<(Option<Which>, &'a str)>;
                    // An annotation family is drawn in its plan alone: no ceiling plan, no 3D view, no elevations.
                    let paper = self.active_family().map(|ed| ed.category).filter(|c| c.is_paper());
                    // Nor a profile, a flat cross-section, as Revit's Profile template has only its Ref. Level plan.
                    let profile = self.active_family().is_some_and(FamilyEditor::is_flat);
                    let groups: Vec<(&str, Entries)> = if let Some(c) = paper {
                        vec![(super::paper_view_name(c), vec![(Some(Which::Plan), "Ref. Level")])]
                    } else if self.active_family().is_some_and(FamilyEditor::is_truss) {
                        // Its one view, a plan to the program, shows a truss from its side.
                        vec![(msg!("Elevations"), vec![(Some(Which::Plan), Side::Front.name())])]
                    } else if profile {
                        vec![(msg!("Floor Plans"), vec![(Some(Which::Plan), "Ref. Level")])]
                    } else {
                        let base = if self.active_family().is_some_and(|ed| ed.planes.iter().any(|p| p.level && !p.datum())) {
                            "Base Level"
                        } else {
                            "Ref. Level"
                        };
                        vec![
                            (msg!("Floor Plans"), vec![(Some(Which::Plan), base)]),
                            (msg!("Ceiling Plans"), vec![(Some(Which::Ceiling), base)]),
                            (msg!("3D Views"), vec![(None, VIEW)]),
                            (msg!("Elevations"), elevations),
                        ]
                    };
                    let shown = self.active_family().and_then(|ed| ed.views.shown);
                    for (group, views) in groups {
                        egui::CollapsingHeader::new(t(group)).id_salt(("family-views", group)).default_open(true).show(ui, |ui| {
                            for (which, view) in views {
                                if ui.selectable_label(shown == which, t(view)).clicked()
                                    && let Some(ed) = self.active_family_mut()
                                {
                                    ed.views.show(which);
                                }
                            }
                        });
                    }
                });
                self.nested_browser(ui);
                if !forms.is_empty() {
                    egui::CollapsingHeader::new(forms_heading).id_salt("family-forms").default_open(true).show(ui, |ui| {
                        let last = forms.len() - 1;
                        for (i, (form, mesh, edit)) in forms.iter().enumerate() {
                            let r = ui.selectable_label(picked(super::select_box::Picked::Form(i)), form);
                            if r.clicked() {
                                asked = Some(Asked::Form(i));
                            }
                            r.context_menu(|ui| {
                                if ui.button(t("Select")).clicked() {
                                    asked = Some(Asked::Form(i));
                                }
                                if ui.add_enabled(!mesh, egui::Button::new(t(edit))).clicked() {
                                    asked = Some(Asked::Edit(i));
                                }
                                // A void cuts the forms listed above it: a profile has one outline and no voids.
                                if !profile {
                                    ui.separator();
                                    if ui.add_enabled(i > 0, egui::Button::new(t("Move Up"))).clicked() {
                                        asked = Some(Asked::Move(i, -1));
                                    }
                                    if ui.add_enabled(i < last, egui::Button::new(t("Move Down"))).clicked() {
                                        asked = Some(Asked::Move(i, 1));
                                    }
                                }
                                ui.separator();
                                if ui.button(t("Delete")).clicked() {
                                    asked = Some(Asked::Delete(Picked::Form(i)));
                                }
                            });
                        }
                    });
                }
                if !symbols.is_empty() {
                    // One entry for each line style (and region type, text, label, dot) with how many it has, folded: a
                    // family drawn from a CAD file has thousands of lines. Unfolded, each is listed; its right-click menu
                    // selects them all.
                    let heading = RichText::new(tf("{} ({} of {})", &[symbols_heading, &all.to_string(), &most.to_string()]));
                    let heading = if all > most { heading.color(pal().error) } else { heading };
                    let shown = egui::CollapsingHeader::new(heading).id_salt("family-symbols").default_open(true).show(ui, |ui| {
                        for (key, items) in &symbols {
                            let r = egui::CollapsingHeader::new(format!("{key} ({})", items.len()))
                                .id_salt(("family-symbols", key.as_str()))
                                .default_open(false)
                                .show(ui, |ui| {
                                    for (i, symbol) in items {
                                        let i = *i;
                                        let r = ui.selectable_label(picked(super::select_box::Picked::Symbol(i)), symbol);
                                        if r.clicked() {
                                            asked = Some(Asked::Symbol(i));
                                        }
                                        r.context_menu(|ui| {
                                            if ui.button(t("Select")).clicked() {
                                                asked = Some(Asked::Symbol(i));
                                            }
                                            if ui.button(t("Delete")).clicked() {
                                                asked = Some(Asked::Delete(Picked::Symbol(i)));
                                            }
                                        });
                                    }
                                });
                            r.header_response.context_menu(|ui| {
                                if ui.button(t("Select All Instances")).clicked() {
                                    asked = Some(Asked::Symbols(items.iter().map(|(i, _)| *i).collect()));
                                }
                            });
                        }
                    });
                    shown.header_response.context_menu(|ui| {
                        if ui.button(t("Join into Polyline")).clicked() {
                            asked = Some(Asked::Join);
                        }
                    });
                }
                // Its connectors, as Revit's browser lists none but its Properties show each: a click selects one.
                if !connectors.is_empty() {
                    egui::CollapsingHeader::new(t("Connectors")).id_salt("family-connectors").default_open(true).show(ui, |ui| {
                        for (i, connector) in connectors.iter().enumerate() {
                            let r = ui.selectable_label(picked(super::select_box::Picked::Connector(i)), connector);
                            if r.clicked() {
                                asked = Some(Asked::Connector(i));
                            }
                            r.context_menu(|ui| {
                                if ui.button(t("Select")).clicked() {
                                    asked = Some(Asked::Connector(i));
                                }
                                if ui.button(t("Delete")).clicked() {
                                    asked = Some(Asked::Delete(Picked::Connector(i)));
                                }
                            });
                        }
                    });
                }
            });
        });
        let project = Arc::clone(&self.session.model);
        let Some(ed) = self.active_family_mut() else { return };
        match asked {
            // Selected, as Revit's browser selects what it lists: its Properties show.
            Some(Asked::Form(i)) => match ed.cutting_click(Some(i)) {
                // Cut, Join and their undoing tools in hand (FE-16b): the row is a pick, a void's too.
                Some(Ok(said)) if !said.is_empty() => self.status = Status { text: said, error: false, folders: Vec::new() },
                Some(Err(e)) => self.status = Status { text: e, error: true, folders: Vec::new() },
                Some(Ok(_)) => {}
                None => ed.select_only_form(i),
            },
            Some(Asked::Symbol(i)) => ed.select_symbol(i),
            Some(Asked::Symbols(all)) => {
                let all: Vec<super::select_box::Picked> = all.into_iter().map(super::select_box::Picked::Symbol).collect();
                ed.selection.apply(&all, super::select_box::How::Replace);
            }
            Some(Asked::Move(i, by)) => ed.move_form(i, by),
            Some(Asked::Join) => self.status = join_lines(ed, &[], &project),
            Some(Asked::Connector(i)) => ed.select_connector(i),
            Some(Asked::Delete(p)) => {
                if let Err(e) = ed.delete_items(&[p]) {
                    self.status = Status { text: e, error: true, folders: Vec::new() };
                }
            }
            Some(Asked::Edit(i)) => {
                ed.select_only_form(i);
                if let Err(e) = ed.edit_form_sketch(i) {
                    self.status = Status { text: e, error: true, folders: Vec::new() };
                }
            }
            None => {}
        }
    }

    /// The family document's view: the modelling view (an adaptive family's) or the 3D preview (another's, turned by a drag, or
    /// as Revit's by Shift and the middle button) filling the pane, its tab over its top left corner with the family's close
    /// button, and its view control bar at the bottom.
    pub(crate) fn family_central(&mut self, ui: &mut Ui) {
        let Some(mut ed) = self.take_family() else { return };
        // Its own Snaps dialog wins once it changed anything; until then the window's settings seed it.
        if !ed.snaps_edited {
            ed.snaps = self.snaps;
        }
        ed.snaps_dialog(ui.ctx());
        if self.snap_once.is_some() && ed.snap_override_tool.as_ref() != Some(&ed.snap_tool()) {
            self.snap_once = None;
            ui.ctx().request_repaint();
        }
        ed.snap_once = self.snap_once;
        (ed.selecting.by_face, ed.selecting.drag_faces) = (self.select_by_face, self.drag_on_selection);
        ed.selecting.pins = self.select_pinned;
        let pane = ui.available_rect_before_wrap();
        self.pane = pane;
        // A plan, an elevation and {3D} are drawn below the tabs that float over the view's top (as they were last drawn),
        // so a plane's name along an elevation's top and the top of what {3D} fits show; above, the canvas.
        // On a whole pixel, as the pane's own top is, so a point on screen stands for the same millimetres as before.
        // And between the Options Bar's row, kept whether or not a card is on it so the view never moves as one comes and
        // goes, and the view-control bar along its foot, so neither a plane's name nor {3D}'s box runs under them.
        let row = if ed.adaptive.is_none() { f32::from(crate::style::gap()) + crate::OPTIONS_CARD } else { 0.0 };
        // An adaptive family's canvas fills the pane, as before.
        let bottom = if ed.adaptive.is_none() {
            (pane.bottom() - self.family_bar_cover - f32::from(crate::style::gap()))
                .floor()
                .max(pane.top() + 64.0)
                .min(pane.bottom())
                .max(pane.top())
        } else {
            pane.bottom()
        };
        let drawn = Rect::from_min_max(
            pos2(pane.left(), (self.tabs_foot + row).ceil().clamp(pane.top(), (bottom - 64.0).max(pane.top()))),
            pos2(pane.right(), bottom),
        );
        self.view_rect = drawn;
        if ed.adaptive.is_none() {
            let paper = crate::canvas::color(bimcraft_core::render::PAPER);
            ui.painter().rect_filled(pane.with_max_y(drawn.top()), 0.0, paper);
            ui.painter().rect_filled(pane.with_min_y(drawn.bottom()), 0.0, paper);
        }
        let values = ed.values();
        let hidden = ed.adaptive.as_ref().map(|d| ed.temp_hidden(d)).unwrap_or_default();
        let tabs = self.active_doc().map(|id| self.doc_tabs(id)).unwrap_or_default();
        // Down to one view, there is nothing to tile: the next view opened comes as a tab, as Tab Windows would have it.
        if tabs.len() < 2 {
            ed.views.tiled = false;
        }
        let tiled = ed.adaptive.is_none() && ed.views.tiled;
        let open: Vec<Option<bimcraft_core::family::views::Which>> = if tiled {
            tabs.iter()
                .filter_map(|s| match s {
                    Sheet::Family(_, view) => Some(*view),
                    _ => None,
                })
                .collect()
        } else {
            Vec::new()
        };
        ed.views.retain_tiles(&open);
        let area = if ed.adaptive.is_some() { pane } else { drawn };
        let panes = if tiled { family_tile_rects(area, tabs.len()) } else { vec![area] };
        let mut activate = None;
        let mut active_pane = area;
        let accepts_input = !self.family_dialog_has_input(ui.ctx(), &ed);
        let freeze = ed.modal() || ui.input(|i| i.pointer.any_down()) || ui.ctx().text_edit_focused();
        for (index, tile) in panes.iter().copied().enumerate() {
            let sheet = if tiled { tabs[index] } else { self.sheet };
            let Sheet::Family(_, view) = sheet else { continue };
            let active = sheet == self.sheet;
            if active {
                active_pane = tile;
                ed.views.pane = Some(tile);
                let mut clipped = tiled.then(|| {
                    let mut child = ui.new_child(UiBuilder::new().id_salt(("family-active-tile", index)).max_rect(tile));
                    child.set_clip_rect(tile.shrink(4.0));
                    child
                });
                let draw_ui = clipped.as_mut().unwrap_or(ui);
                if let Some(which) = view {
                    let base = Arc::clone(&self.session.model);
                    if let Some(e) = ed.view_2d(draw_ui, &base, which, tile, self.thin, accepts_input) {
                        self.status = Status { text: e, error: true, folders: Vec::new() };
                    }
                    if let Some(scale) = ed.views.cache.as_ref().map(|c| c.view.scale) {
                        ed.settle_webs(scale);
                    }
                    if let Some(text) = ed.views.said.take() {
                        self.status = Status { text, error: false, folders: Vec::new() };
                    }
                } else if let Some(d) = ed.adaptive.as_mut() {
                    draw_ui.scope_builder(UiBuilder::new().max_rect(tile), |ui| {
                        let planes = bimcraft_core::family::Planes { planes: &ed.planes, lines: &ed.lines };
                        ed.modeller.house = self.house_colours;
                        adaptive_view::show(ui, d, planes, &mut ed.modeller, &values, tile.size(), &hidden);
                    });
                    if let Some(e) = draw_ui.ctx().data_mut(|w| w.remove_temp::<String>(UiId::unique("adaptive-view-problem"))) {
                        self.status = Status { text: e, error: true, folders: Vec::new() };
                    }
                } else {
                    self.family_3d(draw_ui, &mut ed, tile, accepts_input);
                }
            } else {
                if let Some(which) = view {
                    ed.passive_picture(|ed| ed.tile_view_2d(ui, &self.session.model, which, tile, self.thin, freeze));
                } else {
                    ed.passive_picture(|ed| self.family_tile_3d(ui, ed, tile, freeze));
                }
                let response = ui.interact(tile, UiId::unique(("family-tile", sheet)), Sense::click());
                if response.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if response.clicked() {
                    activate = Some(sheet);
                }
            }
            if tiled {
                ui.painter().rect_stroke(
                    tile.shrink(1.0),
                    0.0,
                    Stroke::new(if active { 3.0 } else { 1.0 }, if active { pal().accent } else { pal().muted }),
                    StrokeKind::Inside,
                );
            }
        }
        let once = ed.snap_once.take().filter(|_| ed.snap_override_tool.as_ref() == Some(&ed.snap_tool()));
        if self.snap_once != once {
            self.snap_once = once;
            ui.ctx().request_repaint();
        }
        if self.snap_once.is_none() {
            ed.snap_override_tool = None;
        }
        // Zoom In Region's drag, over the view (`zoom.rs`).
        ed.zoom_region_drag(ui, active_pane);
        // The window's tabs, the project's and each family document's, over the view's top left corner.
        let mut over = ui.new_child(UiBuilder::new().id_salt("family-view-tabs").max_rect(pane));
        // While the bar is drawn the document is in its place, so its tabs are named.
        self.put_family(ed);
        if let Some(sheet) = activate {
            self.open_sheet(sheet);
        }
        let foot = self.view_tabs(&mut over, !crate::style::compact());
        let Some(mut ed) = self.take_family() else {
            self.tabs_foot = foot.bottom();
            return;
        };
        self.tabs_foot = foot.bottom();
        // The view control bar, at the view's bottom left.
        let mut bar = ui.new_child(UiBuilder::new().id_salt("family-view-bar").max_rect(pane).layout(Layout::bottom_up(Align::Min)));
        let bar_card = crate::style::card([true, true, true, true]).inner_margin(Margin::symmetric(6, 2)).show(&mut bar, |ui| {
            ui.horizontal(|ui| {
                // F8: the document's Detail Level, which each of its views draws its forms and symbols at.
                if ed.adaptive.is_none() {
                    let now = ed.views.detail;
                    let tip = msg!("Detail Level: the forms and symbols each view of the family draws, as their Visibility Settings say");
                    let r = crate::footer::menu_button(ui, "Detail Level", now.name(), tip, None);
                    egui::Popup::menu(&r).show(|ui| {
                        for d in bimcraft_core::graphics::Detail::ALL {
                            if ui.selectable_label(now == d, t(d.name())).clicked() {
                                ed.views.detail = d;
                            }
                        }
                    });
                }
                // {3D}'s Visual Style, as the project's 3D view has it, with its Graphic Display Options.
                if ed.views.shown.is_none() {
                    let now = ed.views.kept.graphics_of(None).style;
                    let tip = msg!("Visual Style: how {3D} draws surfaces: Shaded, Hidden Line or Wireframe");
                    let r = crate::footer::menu_button(ui, "Visual Style", now.name(), tip, None);
                    egui::Popup::menu(&r).show(|ui| {
                        for v in bimcraft_core::graphics::VisualStyle::ALL {
                            if ui.selectable_label(now == v, t(v.name())).clicked() {
                                let mut g = ed.views.kept.graphics_of(None);
                                g.style = v;
                                ed.views.kept.set_graphics(None, g);
                            }
                        }
                        ui.separator();
                        if ui.button(t("Graphic Display Options...")).clicked()
                            && let Some(doc) = self.active_doc()
                        {
                            let options = ed.views.kept.display;
                            self.display_dialog = Some(crate::display::DisplayDialog::for_family(options, doc));
                        }
                    });
                }
                if icon_button(ui, Icon::Fit, "Zoom to Fit").clicked() {
                    ed.zoom_to_fit();
                }
                // FE-3: the rest of Revit's zoom commands, beside it.
                if icon_button(ui, Icon::ZoomRegion, "Zoom In Region").clicked() {
                    ed.zoom_region_tool();
                }
                if icon_button(ui, Icon::ZoomOut, "Zoom Out (2x)").clicked() {
                    ed.zoom_out();
                }
                if icon_button(ui, Icon::ZoomPrevious, "Previous Pan/Zoom").clicked() {
                    ed.previous_zoom();
                }
                // Revit's Preview Visibility: the family as placed, the forms its type hides left out rather than ghosted.
                if ed.adaptive.is_none() {
                    let on = ed.preview_visibility();
                    if crate::small_button(ui, Icon::Visibility, PREVIEW_VISIBILITY, on, PREVIEW_VISIBILITY).clicked() {
                        ed.document.preview_visibility = !on;
                    }
                }
                self.family_temp_menu(ui, &mut ed);
                // Reveal Hidden Elements, as the project's bar has it: what the view hides in magenta, to unhide.
                if ed.adaptive.is_none() {
                    let on = ed.views.kept.revealing(ed.views.shown);
                    let tip = msg!("Reveal Hidden Elements: what the view hides drawn in magenta, so it can be picked and unhidden");
                    if crate::small_button(ui, Icon::Reveal, "Reveal Hidden Elements", on, tip).clicked() {
                        ed.toggle_reveal();
                    }
                }
            });
        });
        self.family_bar_top = bar_card.response.rect.top();
        // Grown or shrunk (wrapped onto another row), the view fits again now, not at the next input.
        let cover = pane.bottom() - self.family_bar_top;
        if (cover - self.family_bar_cover).abs() > 0.5 {
            ui.ctx().request_repaint();
        }
        self.family_bar_cover = cover;
        self.work = pane.with_min_y(pane.top().max(self.tabs_foot));
        // While it hides anything for now, the project's cyan frame round the view, as Revit draws.
        let hiding = ed.temporary().hides() || ed.views.kept.revealing(ed.views.shown);
        if hiding {
            ui.painter().rect_stroke(pane.shrink(1.5), 0.0, Stroke::new(3.0, crate::footer::FRAME), StrokeKind::Inside);
        }
        // While it is on, a frame round the view and its name over it, as Revit marks a view showing what is placed: inside the
        // cyan one when both are, so each shows.
        if ed.adaptive.is_none() && ed.preview_visibility() {
            let inset = if hiding { 4.5 } else { 1.5 };
            ui.painter().rect_stroke(pane.shrink(inset), 0.0, Stroke::new(3.0, super::PREVIEW_FRAME), StrokeKind::Inside);
            let text = t(PREVIEW_VISIBILITY);
            let font = FontId::proportional(13.0);
            let size = ui.painter().layout_no_wrap(text.to_string(), font.clone(), Color32::WHITE).size() + vec2(20.0, 6.0);
            let banner = Rect::from_center_size(pos2(pane.center().x, self.work.top() + 6.0 + size.y / 2.0), size);
            ui.painter().rect_filled(banner, 3.0, super::PREVIEW_FRAME);
            ui.put(banner, egui::Label::new(RichText::new(text).font(font).color(Color32::WHITE).strong()).selectable(false));
        }
        // Why a family that isn't adaptive can't be tried or loaded, in the view under its tab (a dialog open says it itself).
        if ed.adaptive.is_none()
            && ed.dialog.is_none()
            && let Some(problem) = ed.problem()
        {
            let room = self.work.shrink(12.0);
            ui.scope_builder(UiBuilder::new().max_rect(room), |ui| {
                crate::style::card([true; 4]).inner_margin(Margin::symmetric(8, 4)).show(ui, |ui| {
                    ui.label(RichText::new(problem).color(pal().error));
                });
            });
        }
        self.put_family(ed);
    }

    /// The family document's Options Bar: the contextual tab's name; drawing, Revit's Placement Plane; with lines selected, the
    /// depth Create Form gives a solid or a void.
    pub(crate) fn family_options(&mut self, ui: &mut Ui) -> bool {
        let units = self.session.model.units;
        let materials: Vec<String> = self.session.model.materials.keys().cloned().collect();
        let Some(ed) = super::tabs::active_in(&mut self.families, self.sheet) else { return false };
        let Some(name) = context(ed) else { return false };
        if ed.sketching() {
            ui.horizontal(|ui| {
                ui.set_min_height(24.0);
                // A dimension selected while sketching: its Label and Value.
                if let Some(g) = ed.sketch.as_ref().and_then(|s| s.selected_dim) {
                    if let Some(e) = super::sketch_dims::dimension_bar(ui, ed, g, units) {
                        self.status = Status { text: e, error: true, folders: Vec::new() };
                    }
                    return;
                }
                ui.label(t(name));
                ui.separator();
                super::sketch::options_bar(ui, ed, units);
                if let Some(e) = super::typed::length_bar(ui, ed) {
                    self.status = Status { text: e, error: true, folders: Vec::new() };
                }
            });
            return true;
        }
        let values = ed.values();
        let lines = ed.adaptive.as_ref().is_some_and(|d| !adaptive_view::selected(d, &ed.modeller, &values).1.is_empty());
        let drawing = !matches!(ed.modeller.tool, Draw::Modify);
        let planes = ed.adaptive.as_ref().map(|d| work_planes(d, ed.plane_set())).unwrap_or_default();
        ui.horizontal(|ui| {
            ui.set_min_height(24.0);
            ui.label(t(name));
            // Paint's material, as the project's Options Bar gives it.
            if ed.views.painting == Some(false) {
                ui.separator();
                let label = ui.label(t("Material:"));
                let now = ed.paint_material(&materials).unwrap_or_default();
                if let Some(n) = crate::properties::combo(ui, (0, "family-paint-material"), label.id, &now, &materials) {
                    ed.views.paint_material = n;
                }
            }
            // The line tool's Chain, Sides, Radius and Offset.
            if ed.drawing_lines() {
                ui.separator();
                super::line_tool::options_bar(ui, &mut ed.views.lines);
                return;
            }
            // A Modify tool's options.
            let views = &mut ed.views;
            if let Some(m) = views.modify.as_mut() {
                ui.separator();
                if let Some(a) = super::modify::options_bar(ui, &mut views.modify_options, &mut m.tool, units) {
                    m.typed = Some(a);
                }
                return;
            }
            if drawing {
                ui.separator();
                let l = ui.label(t("Placement Plane"));
                let shown = if ed.modeller.picking_plane {
                    t(PICK).to_string()
                } else {
                    planes.iter().find(|(p, _)| *p == ed.modeller.work_plane).map(|(_, n)| n.clone()).unwrap_or_default()
                };
                let list = ComboBox::from_id_salt("family-placement-plane").selected_text(shown).width(280.0).show_ui(ui, |ui| {
                    // As Revit's: Pick first, a plane picked in the view.
                    if ui.selectable_label(ed.modeller.picking_plane, t(PICK)).clicked() {
                        ed.modeller.picking_plane = true;
                    }
                    for (plane, label) in &planes {
                        ui.selectable_value(&mut ed.modeller.work_plane, plane.clone(), label);
                    }
                });
                list.response.labelled_by(l.id);
            }
            // How deep Create Form extrudes a closed profile.
            if lines {
                ui.separator();
                let l = ui.label(t("Depth"));
                ui.add(crate::length::model(&mut ed.modeller.depth, 1.0..=100_000.0)).labelled_by(l.id);
            }
            // Component's family and type (T6a).
            super::nested::placing_options(ui, ed);
            // A nested instance's Label (T24): the family type parameter that picks its family and type.
            if let Some(i) = ed.selected_nested()
                && ed.placing.is_none()
            {
                ui.separator();
                ed.nested_label_options(ui, i);
            }
            // A dimension's Label, as Revit's Options Bar has it (T19).
            if let Some(g) = ed.selected_dimension() {
                ui.separator();
                if let Some(e) = ed.dimension_options(ui, g) {
                    self.status = Status { text: e, error: true, folders: Vec::new() };
                }
            }
            // A selected extrusion's (or Blend's) Depth on the Options Bar: a sweep has no ends to measure.
            let driven = ed.selected_form().map(|i| ed.driven_ends(i)).unwrap_or_default();
            let profile = ed.category == bimcraft_core::family::Category::Profile;
            if let Some(i) = ed.selected_form()
                && !profile
                && let Some(f) = ed.forms.get_mut(i)
                && !f.revolve
                && !f.fixed()
                && !f.original.kind().swept()
            {
                ui.separator();
                super::extrusion::depth(ui, units, f, &values, driven);
            }
        });
        true
    }

    /// Whether the family document's Options Bar has anything to show: only with a contextual tab, as Revit's.
    pub(crate) fn family_has_options(&self) -> bool {
        self.active_family().is_some_and(|ed| context(ed).is_some())
    }

    /// What the family document's status bar asks for: an adaptive family's modelling view's tool, or how another's preview turns.
    pub(crate) fn family_prompt(&self) -> Option<&'static str> {
        let ed = self.active_family()?;
        // Zoom In Region armed (FE-3), over whatever else is in hand.
        if ed.zoom_region_armed() {
            return Some(msg!("Zoom In Region: drag a rectangle over the view to fit it. Esc cancels."));
        }
        if ed.writing.is_some() {
            return Some(FamilyEditor::writing_prompt());
        }
        // A paste following the pointer.
        if ed.pasting() {
            return Some(msg!("Paste: click where the copies go; Esc cancels."));
        }
        if let Some(s) = ed.sketch.as_ref() {
            // Align on the sketch's lines (F7b).
            if ed.views.aligning.is_some() {
                return Some(match s.align_from {
                    None => msg!("Click the reference to align to: a reference plane, a reference line or a line."),
                    Some(_) => msg!("Click the line of the sketch that moves onto it; its padlock locks them."),
                });
            }
            // A dimension tool while sketching: its prompt, as outside sketch mode.
            if ed.views.dimensioning.is_some() {
                return Some(dimension_prompt(ed.views.dim_kind));
            }
            // A dimension selected while sketching: what can be done to it.
            if s.selected_dim.is_some() {
                return Some(msg!(
                    "Click a padlock to lock or unlock its length, EQ to make a string's lengths equal; the Options Bar gives its Label and Value; Delete takes it away."
                ));
            }
            return Some(super::sketch::prompt(s, &ed.views.modify_options));
        }
        if let Some(text) = ed.cutting_prompt() {
            return Some(text);
        }
        // Paint or Remove Paint in hand, as the project's prompt.
        if let (None, Some(remove)) = (ed.adaptive.as_ref(), ed.views.painting) {
            return Some(if remove {
                msg!("Click a painted face to take its paint off.")
            } else {
                msg!("Click a face to paint it with the material in the Options Bar; the 3D view orbits as ever.")
            });
        }
        // The line tool: what its shape takes next.
        if let (None, Some(text)) = (ed.adaptive.as_ref(), ed.line_prompt()) {
            return Some(text);
        }
        // A Modify tool in hand, in a plan, an elevation or {3D}: its own prompt.
        if let (None, Some(m)) = (ed.adaptive.as_ref(), ed.views.modify.as_ref()) {
            return Some(super::modify::prompt(&m.tool, &ed.views.modify_options, false));
        }
        Some(match (ed.views.shown, ed.adaptive.is_some()) {
            (Some(_), true) => msg!("An adaptive family's plans and elevations show its test placement; model it in {3D}."),
            (Some(_), false) if ed.views.picking.is_some_and(|p| p.line) => {
                msg!("Click a reference line: the work plane it was sketched in. Esc goes back to the dialog.")
            }
            (Some(_), false) if ed.views.picking.is_some() => {
                msg!("Click a reference plane or a datum for the work plane. Esc goes back to the dialog.")
            }
            (Some(_), false) if ed.views.drawing.is_some() && ed.views.drawing_line => {
                msg!("Click two points: a reference line between them, on the view's work plane.")
            }
            (Some(_), false) if ed.views.drawing.is_some() => msg!("Click two points: a reference plane through them."),
            (Some(_), false) if ed.views.dimensioning.is_some() => dimension_prompt(ed.views.dim_kind),
            (_, false) if ed.views.corner == Some(None) => msg!("Trim/Extend to Corner: click a line, on the part to keep."),
            (_, false) if ed.views.corner.is_some() => msg!("Trim/Extend to Corner: click the other line, on the part to keep."),
            (_, false) if ed.views.aligning.as_ref().is_some_and(Option::is_none) => msg!("Click the reference to align to."),
            (_, false) if ed.views.aligning.is_some() => msg!("Click what moves onto it."),
            (Some(_), false) if ed.placing.is_some() => msg!("Click where the component goes, on the view's work plane."),
            (Some(_), false) if ed.views.measuring.as_ref().is_some_and(|m| m.first.is_some()) => {
                msg!("Measure: click the second point; Esc lets the first go.")
            }
            (Some(_), false) if ed.measuring() => msg!("Measure: click the first point (Shift keeps the second square)."),
            (Some(_), false) if ed.views.pivoting.is_some() => {
                msg!("Click the point it turns about: where two planes cross, a line's end, a point of a sketch, or anywhere.")
            }
            (Some(_), false) if ed.copying() => {
                msg!("Copying the selection: let go to put the copies there, Ctrl let go first to move it instead; Esc gives it up.")
            }
            (Some(_), false) if ed.moving() => msg!("Moving the selection: let go to put it there; Esc gives the move up."),
            (Some(_), false) if ed.views.over_selected && ed.views.ctrl => msg!(
                "Drag with Ctrl to copy what is selected, the copies selected after (a lock to what isn't copied is dropped); let Ctrl go to move it instead."
            ),
            (Some(_), false) if ed.views.over_selected => msg!(
                "Drag to move what is selected (what a lock, a label or a formula holds stays, and the move is refused); click to select, Ctrl to add, Shift to take away."
            ),
            // Drag Elements on Selection on, where a face selects: a face is its element's to drag, said first so it shows.
            (Some(_), false) if ed.selecting.drag_faces && ed.selecting.by_face && ed.selected_form().is_some() => msg!(
                "Drag a face to move what it is of, a selected form's arrows to move its sides and ends, from nothing to box; click to select, Ctrl to add, Shift to take away."
            ),
            (Some(_), false) if ed.selecting.drag_faces && ed.selecting.by_face => msg!(
                "Drag a face to move what it is of, from nothing to box; click a form, a nested instance, a reference plane, a reference line or a dimension to select it, Ctrl to add, Shift to take away."
            ),
            // A profile's lines: never a form's words.
            (Some(_), false) if ed.lines_selected().is_some() => msg!(
                "Drag a selected line's arrow to move it; click a profile line or a symbolic line to pick it, Ctrl to add, Shift to take away; drag from nothing to box."
            ),
            (Some(_), false) if ed.category == bimcraft_core::family::Category::Profile => msg!(
                "Click a profile line, a symbolic line, a reference plane or a dimension to select it, Ctrl to add, Shift to take away; drag from nothing to box (left to right a window, right to left a crossing)."
            ),
            (Some(_), false) if ed.is_truss() => super::truss::prompt(),
            (Some(_), false) if ed.selected_form().is_some() => msg!(
                "Drag a selected form's arrows to move its sides and ends; click a form, a nested instance, a reference plane, a reference line or a dimension to select it, Ctrl to add, Shift to take away; drag from nothing to box."
            ),
            (Some(_), false) => msg!(
                "Click a form, a nested instance, a reference plane, a reference line or a dimension to select it, Ctrl to add, Shift to take away; drag from nothing to box (left to right a window, right to left a crossing); drag a selected plane to move it, a grip to turn or stretch."
            ),
            (None, true) => adaptive_view::prompt(&ed.modeller),
            (None, false) => msg!(
                "Click a form or a nested instance to select it. A drag or Shift and the middle button orbit, the middle button pans, the wheel zooms."
            ),
        })
    }

    /// Undo in a family document: one step back through its own history, done when the frame ends; the project's is not touched.
    pub(crate) fn family_undo(&mut self) {
        if let Some(ed) = self.active_family_mut() {
            // While sketching, the sketch's own last change.
            if ed.sketching() {
                ed.undo_sketch();
            } else {
                ed.ask.undo = true;
            }
        }
    }

    /// Redo in a family document: a step undone done again.
    pub(crate) fn family_redo(&mut self) {
        if let Some(ed) = self.active_family_mut().filter(|ed| !ed.sketching()) {
            ed.ask.redo = true;
        }
    }

    /// What Find lists on a family tab, by name: what the family document does itself (Modify, Delete, Align and Aligned
    /// Dimension in a plan or an elevation, the selection's commands, the Modify panel's tools and the clipboard's, Measure, Create Similar, the view's graphics, Temporary Hide/Isolate, Zoom to Fit in the view shown,
    /// its {3D} view) and what is the window's (Properties, Project Browser, Keyboard Shortcuts). The project's tools are left
    /// out: from a family tab they would change the project out of sight. [`family_find_action`](Self::family_find_action)
    /// does each, as its button does.
    pub(crate) fn family_find_actions(&self) -> Vec<&'static str> {
        let Some(ed) = self.active_family() else { return Vec::new() };
        // A sweep's own mode draws nothing, nor does Pick Edges: the sketch's tools wait for Sketch Path or Edit Profile.
        let waits = ed.sketch.as_ref().is_some_and(|s| s.parent() || s.follow.picking);
        let mut out = vec!["Modify"];
        if !waits {
            out.push("Delete");
        }
        if ed.editing_2d() && ed.sketch.is_none() {
            out.extend(["Aligned Dimension", "Align", msg!("Reference Line")]);
        } else if ed.editing_2d() && !waits {
            // While a form is sketched, the dimensions where the view sees the sketch's plane flat.
            out.push("Aligned Dimension");
        }
        // Align in {3D}, on what the picture shows.
        if ed.aligns_in_3d() {
            out.push("Align");
        }
        // The selection's commands (FE-20) outside a sketch and the status bar's toggles where they apply.
        if ed.adaptive.is_none() && !ed.sketching() {
            out.extend([msg!("Filter Selection"), msg!("Select Previous"), msg!("Select by ID")]);
        }
        if ed.adaptive.is_none() {
            out.push(msg!("Select Pinned Elements"));
        }
        if ed.adaptive.is_none() && ed.picks_by_face() {
            out.extend([msg!("Select Elements by Face"), msg!("Drag Elements on Selection")]);
        }
        if ed.can_pin(true) {
            out.push("Pin");
        }
        if ed.can_pin(false) {
            out.push("Unpin");
        }
        // The Modify panel's tools, in a family that isn't adaptive: one that can't be used now says why, as its greyed
        // button's tooltip does.
        if ed.adaptive.is_none() && !waits {
            out.extend(super::modify::FIND.iter().map(|(name, _)| *name));
            out.extend(super::clipboard::FIND.iter().map(|(name, _)| *name));
        }
        // Measure in a plan or an elevation, and Create Similar, outside a sketch of a family that isn't adaptive.
        if ed.adaptive.is_none() && !ed.sketching() {
            if ed.editing_2d() {
                out.push("Measure");
            }
            out.push("Create Similar");
        }
        if ed.cutting_blocked().is_none() {
            out.extend(super::cutting::CutTool::ALL.map(super::cutting::CutTool::action));
        }
        // Paint and Remove Paint, on a family that isn't adaptive, outside a sketch.
        if ed.paint_ready() {
            out.extend(["Paint", "Remove Paint"]);
        }
        // Manage's (FE-19), outside a sketch.
        if !ed.sketching() {
            out.extend(["Object Styles", "Materials", "Project Units", "Purge Unused", "Line Styles", "Line Patterns", "Fill Patterns"]);
        }
        // The view shown's graphics, for the session: Visibility/Graphics, {3D}'s visual styles and Graphic Display Options,
        // the floor plan's View Range, Hide in View and its undoing, Reveal Hidden Elements and Override Graphics, in a family
        // that isn't adaptive (whose views hide for now only); and the window's Thin Lines.
        out.push("Thin Lines");
        if ed.adaptive.is_none() {
            out.extend([
                "Visibility/Graphics",
                "Wireframe",
                "Hidden Line",
                "Shaded",
                "Graphic Display Options",
                "View Range",
                "Hide Element",
                "Hide Category",
                "Unhide Elements",
                "Unhide Category",
                "Reveal Hidden Elements",
                "Override Graphics by Element",
            ]);
        }
        out.extend([
            "Temporary Hide Element",
            "Temporary Hide Category",
            "Temporary Isolate Element",
            "Temporary Isolate Category",
            "Reset Temporary Hide/Isolate",
            "3D View",
        ]);
        // The window's commands: Close Inactive Views, Tile Windows and Tab Windows (this family's views together or one at a
        // time, but for an adaptive family, whose modelling view keeps the whole canvas), and Repeat Last Command outside a
        // sketch.
        out.push("Close Inactive Views");
        if ed.adaptive.is_none() {
            out.extend(["Tile Windows", "Tab Windows"]);
        }
        if !ed.sketching() {
            out.push("Repeat Last Command");
        }
        out.push("Zoom to Fit");
        // Selection Box, from any of its views.
        if ed.adaptive.is_none() {
            out.push(msg!("Selection Box"));
        }
        // Find/Replace on its text, outside a sketch; Edit Witness Lines in a plan or an elevation.
        if ed.adaptive.is_none() && ed.sketch.is_none() {
            out.push("Find/Replace");
            if ed.editing_2d() {
                out.push("Edit Witness Lines");
            }
        }
        out.extend(["Properties", "Project Browser", "Keyboard Shortcuts"]);
        out.extend(
            crate::shortcuts::registry().actions().iter().filter(|a| a.category == crate::shortcuts::Category::Snaps).map(|a| a.label),
        );
        out
    }

    /// One of `family_find_actions` done on the active family document, as its own keys and ribbon do it; whether it was one.
    pub(crate) fn family_find_action(&mut self, action: &str) -> bool {
        if !self.family_find_actions().contains(&action) {
            return false;
        }
        let temp = |category| super::temp_hide::Asked::Hide { category };
        let isolate = |category| super::temp_hide::Asked::Isolate { category };
        match action {
            "Modify" => {
                let Some(ed) = self.active_family_mut() else { return false };
                // While a form is sketched, the sketch's Modify: its Draw panel's shape put down.
                match ed.sketch.as_mut() {
                    Some(s) => {
                        s.set_tool(None, false);
                        ed.views.aligning = None;
                        ed.views.dimensioning = None;
                        ed.views.witnessing = None;
                    }
                    None => ed.modify_tool(),
                }
            }
            _ if super::clipboard::found(action).is_some() => {
                if let Some(c) = super::clipboard::found(action) {
                    self.family_clipboard_asked(c);
                }
            }
            _ if super::modify::found(action).is_some() => {
                let Some(ed) = self.active_family_mut() else { return false };
                let Some(tool) = super::modify::found(action) else { return false };
                match ed.modify_tool_on(tool) {
                    Ok(()) => self.status = Status::default(),
                    Err(text) => self.status = Status { text, error: true, folders: Vec::new() },
                }
            }
            "Cut Geometry" | "Uncut Geometry" | "Join Geometry" | "Unjoin Geometry" | "Switch Join Order" => {
                let Some(ed) = self.active_family_mut() else { return false };
                if let Some(mode) = super::cutting::CutTool::of(action) {
                    self.status = match ed.cutting_tool(mode) {
                        Ok(()) => Status::default(),
                        Err(text) => Status { text, error: true, folders: Vec::new() },
                    };
                }
            }
            "Measure" | "Create Similar" => {
                let Some(ed) = self.active_family_mut() else { return false };
                if action == "Measure" {
                    ed.measure_tool();
                } else if let Err(text) = ed.create_similar() {
                    self.status = Status { text, error: true, folders: Vec::new() };
                }
            }
            "Paint" | "Remove Paint" => {
                let Some(ed) = self.active_family_mut() else { return false };
                ed.paint_tool(action == "Remove Paint");
            }
            "Filter Selection" | "Select Previous" | "Select by ID" => {
                let Some(ed) = self.active_family_mut() else { return false };
                match action {
                    "Filter Selection" => ed.open_filter(),
                    "Select Previous" => ed.select_previous(),
                    _ => ed.open_select_by_id(),
                }
            }
            "Object Styles" | "Materials" | "Purge Unused" | "Line Styles" | "Line Patterns" | "Fill Patterns" => {
                let Some(ed) = self.active_family_mut() else { return false };
                ed.ask.manage = Some(match action {
                    "Object Styles" => super::Manage::ObjectStyles,
                    "Materials" => super::Manage::Materials,
                    "Line Styles" => super::Manage::LineStyles,
                    "Line Patterns" => super::Manage::LinePatterns,
                    "Fill Patterns" => super::Manage::FillPatterns,
                    _ => super::Manage::Purge,
                });
            }
            "Project Units" => {
                let Some(ed) = self.active_family_mut() else { return false };
                ed.doc_tab = super::DocTab::Manage;
                self.open_project_units();
            }
            "Visibility/Graphics" => self.family_vg(),
            "Thin Lines" => self.thin = !self.thin,
            "Wireframe" => self.family_style(bimcraft_core::graphics::VisualStyle::Wireframe),
            "Hidden Line" => self.family_style(bimcraft_core::graphics::VisualStyle::HiddenLine),
            "Shaded" => self.family_style(bimcraft_core::graphics::VisualStyle::Shaded),
            "Graphic Display Options" => self.family_display(),
            "View Range" => self.family_view_range(),
            "Hide Element"
            | "Hide Category"
            | "Unhide Elements"
            | "Unhide Category"
            | "Reveal Hidden Elements"
            | "Override Graphics by Element" => self.family_view_element(action),
            "Select Elements by Face" => self.select_by_face = !self.select_by_face,
            "Drag Elements on Selection" => self.drag_on_selection = !self.drag_on_selection,
            "Select Pinned Elements" => self.select_pinned = !self.select_pinned,
            "Pin" | "Unpin" => {
                let Some(ed) = self.active_family_mut() else { return false };
                ed.pin_selected(action == "Pin");
            }
            "Selection Box" => self.family_selection_box(),
            "Close Inactive Views" => self.close_inactive_family_views(),
            "Tile Windows" | "Tab Windows" => {
                if let Some(ed) = self.active_family_mut() {
                    ed.views.tiled = action == "Tile Windows";
                }
            }
            "Repeat Last Command" => {
                if let Some(ed) = self.active_family_mut().filter(|ed| ed.sketch.is_none() && !ed.modal())
                    && let Err(text) = ed.repeat_last_tool()
                {
                    self.status = Status { text, error: true, folders: Vec::new() };
                }
            }
            "Find/Replace" => {
                if let Some(ed) = self.active_family_mut() {
                    ed.open_find_replace();
                }
            }
            "Edit Witness Lines" => {
                if let Some(ed) = self.active_family_mut() {
                    ed.witness_tool();
                }
            }
            "Delete" => {
                let Some(ed) = self.active_family_mut() else { return false };
                // The dimension selected while sketching, else a sketch's lines picked, else what is selected, as the Delete
                // key does.
                if let Some(g) = ed.sketch.as_ref().and_then(|s| s.selected_dim) {
                    ed.delete_dimension(g);
                } else if let Some(s) = ed.sketch.as_mut() {
                    s.delete_picked();
                } else if ed.deletable()
                    && let Err(text) = ed.delete_selected()
                {
                    self.status = Status { text, error: true, folders: Vec::new() };
                }
            }
            "Aligned Dimension" | "Align" | "Reference Line" => {
                let Some(ed) = self.active_family_mut() else { return false };
                match action {
                    "Align" => ed.align_tool(),
                    "Reference Line" => ed.reference_line_tool(),
                    _ => ed.dimension_tool(),
                }
            }
            "Temporary Hide Element" => self.family_temp(temp(false)),
            "Temporary Hide Category" => self.family_temp(temp(true)),
            "Temporary Isolate Element" => self.family_temp(isolate(false)),
            "Temporary Isolate Category" => self.family_temp(isolate(true)),
            "Reset Temporary Hide/Isolate" => self.family_temp(super::temp_hide::Asked::Reset),
            "3D View" => {
                if let Some(ed) = self.active_family_mut() {
                    ed.views.show(None);
                }
            }
            // The family's {3D}, the window's palettes and dialogs: as anywhere.
            _ => return self.execute_shortcut_action(action),
        }
        true
    }

    /// The chords a family tab takes from the registry: its own Save, Save As, Find, Undo and Redo, and the window's palettes
    /// and dialogs, which act the same there. A project tool's chord is the project's, and a family tab leaves it.
    const FAMILY_CHORDS: &'static [&'static str] = &[
        "cmd.new",
        "cmd.open",
        "cmd.save",
        "ui.file.save_as",
        "ui.find",
        "cmd.undo",
        "cmd.redo",
        "ui.palette.properties",
        "ui.palette.browser",
        "ui.settings",
        "ui.settings.shortcuts",
        "ui.view.3d",
        "ui.view.zoom_fit",
        "ui.assistant",
    ];

    /// Editing actions shared by family sequences and custom chords.
    pub(super) const FAMILY_EDIT_SHORTCUTS: &'static [&'static str] =
        &["app.select_pinned", "cmd.pin", "cmd.unpin", "cmd.measure", "legacy.create_similar"];

    /// Save and Save As on a family tab (the Quick Access Toolbar's Save, File > Save Family and Save Family As…, Ctrl+S and
    /// Ctrl+Shift+S): the active family document to its file, as Revit saves the active document; the project never.
    pub(crate) fn family_save(&mut self, ask: bool) {
        if let Some(ed) = self.active_family_mut() {
            if ask {
                ed.ask.save = true;
            } else {
                ed.ask.save_in_place = true;
            }
        }
    }

    pub(crate) fn family_dialog_has_input(&self, ctx: &Context, ed: &FamilyEditor) -> bool {
        ed.modal() || ed.views.kept.dialog_open() || self.keys_taken(ctx) || ctx.memory(|m| m.top_modal_layer().is_some())
    }

    /// The family document's keys: the chords Keyboard Shortcuts assigned (Ctrl+S saves the family, Ctrl+Shift+S asks where,
    /// Ctrl+K opens Find, Ctrl+Z and Ctrl+Y undo and redo a step of the document's own), and the two letters of Temporary
    /// Hide/Isolate (`temp_hide.rs`), unless a field being typed in (whose own they are) or a dialog has them; Ctrl+S and
    /// Ctrl+K work while a field has the keyboard, as on a project's tab.
    pub(crate) fn family_keys(&mut self, ctx: &Context) {
        let Some(ed) = self.active_family() else { return };
        // A dialog of the document's, of its views', or of the window's has the keys.
        if self.family_dialog_has_input(ctx, ed) {
            return;
        }
        {
            let focused = ctx.text_edit_focused();
            let events: Vec<Event> = ctx.input(|i| i.events.clone());
            let mut handled: Vec<(egui::Key, Option<egui::Key>, egui::Modifiers)> = Vec::new();
            for event in &events {
                let Event::Key { key, physical_key, pressed: true, repeat: false, modifiers, .. } = event else { continue };
                let physical = physical_key.unwrap_or(*key);
                let chord = crate::shortcuts::KeyChord::from_event(physical, *modifiers);
                let Some(action) = self.shortcuts.action_for_chord(&chord).cloned() else { continue };
                let accepted = if crate::shortcuts::is_snap_override(&action) || Self::FAMILY_EDIT_SHORTCUTS.contains(&action.as_ref()) {
                    !focused
                } else {
                    // The document's own handlers still take its ordinary bare keys.
                    (modifiers.ctrl || modifiers.alt || modifiers.command || modifiers.mac_cmd)
                        && (!focused || matches!(physical, egui::Key::S | egui::Key::K))
                        && Self::FAMILY_CHORDS.contains(&action.as_ref())
                };
                if !accepted {
                    continue;
                }
                handled.push((*key, *physical_key, *modifiers));
                self.typed.clear();
                self.family_shortcut_action(ctx, &action);
            }
            crate::consume_key_events(ctx, &handled);
        }
        if ctx.text_edit_focused() {
            return;
        }
        // Escape gives up an override before the drawing or tool it was waiting on.
        if self.snap_once.is_some() && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            self.snap_once = None;
            return;
        }
        // The numbers of the shape being drawn, before a letter or Escape is read as anything else.
        let units = self.session.model.units;
        if !egui::Popup::is_any_open(ctx)
            && let Some(s) = self.active_family_mut().and_then(|ed| ed.sketch.as_mut())
            && let Some(e) = s.type_numbers(ctx, units)
        {
            self.status = Status { text: e, error: true, folders: Vec::new() };
        }
        // Letters typed, but not while a menu has the keys.
        if !egui::Popup::is_any_open(ctx) {
            self.family_typed(ctx);
        }
        // Ctrl+C, Ctrl+X and Ctrl+V in a family that isn't adaptive: the window's Copy, Cut and Paste, taken as on a
        // project's tab (`BimApp::clipboard_events`), for the family's clipboard.
        // Not while a dialog of the window's has the keys, as on a project's tab.
        if !self.keys_taken(ctx) && self.active_family().is_some_and(|ed| ed.adaptive.is_none()) {
            self.clipboard_events(ctx);
        }
        let Some(ed) = self.active_family_mut() else { return };
        // Zoom In Region armed: Escape gives it up, and nothing else.
        if ed.zoom_region_armed() && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            ed.cancel_zoom_region();
            return;
        }
        // Sketch mode: Escape lets the shape's points go, then its tool; Delete takes the lines picked away; Ctrl+Z takes back
        // the sketch's own last change. The document's history waits for Finish.
        if let Some(s) = ed.sketch.as_mut() {
            if ctx.input(|i| i.key_pressed(egui::Key::Enter)) {
                s.finish_curve();
            }
            if s.pasting.is_some() && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                // A paste following the pointer given up first.
                s.pasting = None;
            } else if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                // A dimension tool's references let go, then the tool; the dimension selected; Align's reference, then Align
                // itself; else the sketch's own Escape.
                if let Some(refs) = ed.views.dimensioning.as_mut() {
                    if refs.is_empty() {
                        ed.views.dimensioning = None;
                        ed.views.witnessing = None;
                    } else {
                        refs.clear();
                    }
                } else if s.selected_dim.is_some() {
                    s.selected_dim = None;
                } else if ed.views.aligning.is_some() && s.align_from.is_none() && s.offer.is_none() {
                    ed.views.aligning = None;
                } else {
                    s.escape();
                }
            }
            if ctx.input(|i| i.key_pressed(egui::Key::Delete)) {
                // The dimension selected, else the lines picked.
                match s.selected_dim {
                    Some(g) => ed.delete_dimension(g),
                    None => s.delete_picked(),
                }
            }
            return;
        }
        // Escape lets a selected form go, though a button clicked has the keyboard (the window's own Escape does it otherwise).
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            // The plane being drawn first, then the tool, then the selection.
            // A handle being dragged first: the form put back as it was.
            if ed.views.pasting.take().is_some()
                || ed.cancel_drags()
                || ed.stop_picking()
                || ed.views.pivoting.take().is_some()
                || ed.modify_escape()
                || ed.measure_escape()
                || ed.cutting_escape()
                || ed.views.painting.take().is_some()
                || ed.views.witnessing.take().is_some()
            {
            } else if let Some(refs) = ed.views.dimensioning.as_mut() {
                if refs.is_empty() {
                    ed.views.dimensioning = None;
                    ed.views.witnessing = None;
                } else {
                    refs.clear();
                }
            } else if let Some(first) = ed.views.corner {
                // Trim/Extend to Corner: the first line let go, then the tool.
                ed.views.corner = first.map(|_| None);
            } else if let Some(first) = ed.views.aligning {
                // A first pick (a reference, or a symbol's line) let go; with none, Align put down.
                ed.views.aligning = first.is_some().then_some(None);
                ed.views.align_lock = None;
            } else if ed.selected_dimension().is_some() {
                ed.let_everything_go();
            } else if let Some(first) = ed.views.drawing {
                ed.views.drawing = first.map(|_| None);
            } else {
                ed.let_form_go();
            }
        }
        let pressed = |m: egui::Modifiers, k: egui::Key| ctx.input_mut(|i| i.consume_key(m, k));
        let mut refused = None;
        // Delete takes what is selected away, as the ribbon's Delete does (a text field with the keyboard keeps the key).
        if ed.deletable()
            && !ctx.egui_wants_keyboard_input()
            && pressed(egui::Modifiers::NONE, egui::Key::Delete)
            && let Err(e) = ed.delete_selected()
        {
            refused = Some(e);
        }
        // Ctrl+Shift+Z redoes, as its binding says; the sketch's own Z is the sketch's, above.
        if let Some(text) = refused {
            self.status = Status { text, error: true, folders: Vec::new() };
        }
    }

    /// One of the registry's actions done on the active family document where the document does it itself, else as the window
    /// does everywhere: Save saves the family (asking where when its file is unknown), Find opens, Undo and Redo step through
    /// the document's own history, and its two-letter actions are the document's.
    fn family_shortcut_action(&mut self, ctx: &Context, action: &str) {
        match action {
            "cmd.save" => self.family_save(false),
            "ui.file.save_as" => self.family_save(true),
            "ui.find" => self.find = Some(String::new()),
            "cmd.undo" => self.family_undo(),
            "cmd.redo" => self.family_redo(),
            _ => {
                if !self.execute_action(ctx, action) {
                    self.status = Status { text: t("That shortcut has nothing to do here").to_string(), error: true, folders: Vec::new() };
                }
            }
        }
    }

    /// The dialogs a family document's ribbon opens: Family Types (its types and one table of its parameters: `types_dialog`) and Family
    /// Category and Parameters (its name, category, options (`options.rs`) and, for a door or a window, how it opens). Apply keeps what is typed,
    /// Cancel puts back what was there when the dialog opened or last applied, OK keeps it and closes the dialog.
    pub(crate) fn document_dialogs(&mut self, ctx: &Context, ed: &mut FamilyEditor, materials: &[String]) {
        // Model by Code's window, beside the view, which it leaves free.
        ed.code_dialog(ctx);
        // Associate Family Parameter, from a row's "=": a parameter New Parameter makes goes in the family at once, as in Revit.
        ed.associate_dialog(ctx);
        // F7: Constraints are not satisfied, and Create Parameter… for a dimension's label.
        ed.constraints_dialog(ctx);
        ed.create_parameter_dialog(ctx);
        // T12: the Work Plane dialog and Go To View.
        let base = Arc::clone(&self.session.model);
        if let Some(e) = ed.work_plane_dialog(ctx, &base) {
            self.status = Status { text: e, error: true, folders: Vec::new() };
        }
        ed.go_to_view_dialog(ctx);
        // Paste Aligned to Selected Views.
        if let Some(done) = ed.paste_views_dialog(ctx) {
            self.clipboard_said(done.map(Some));
        }
        // F8: Family Element Visibility Settings.
        ed.visibility_dialog(ctx);
        // Array's dialog, asking how.
        self.family_array_window(ctx, ed);
        // Edit Label, on a label of the family's, which may show the project's parameters; its Browse… asks for a dictionary.
        ed.edit_label_dialog(ctx, &self.session.model);
        if ed.label_dialog.as_mut().is_some_and(|d| std::mem::take(&mut d.browse)) {
            let dialog = rfd::AsyncFileDialog::new().add_filter(t("Parameters"), &["bimparams", "xlsx", "csv", "txt"]);
            self.ask_file(ctx, dialog, false, |app, path| {
                if let Some(d) = app.active_family_mut().and_then(|ed| ed.label_dialog.as_mut()) {
                    d.source = super::edit_label::Source::File(path.to_string_lossy().into_owned());
                }
            });
        }
        // FE-19: Manage > Purge Unused, on the draft.
        ed.purge_dialog(ctx);
        // Annotate > Find/Replace, on the family's text.
        if let Some(said) = ed.find_replace_dialog(ctx) {
            self.status = Status { text: said.text, error: said.error, folders: Vec::new() };
        }
        // Insert > Import CAD, on a drawing's layers.
        let base = Arc::clone(&self.session.model);
        if let Some(done) = ed.cad_dialog(ctx, &base) {
            self.status = match done {
                Ok(n) => Status { text: tf("Import CAD: {} lines brought in", &[&n.to_string()]), error: false, folders: Vec::new() },
                Err(text) => Status { text, error: true, folders: Vec::new() },
            };
        }
        // FE-20: Filter, Select by ID and IDs of Selection.
        if let Some(said) = ed.selection_dialogs(ctx) {
            self.status = said;
        }
        let Some(dialog) = ed.dialog else {
            ed.document.dialog_saved = None;
            ed.document.category_shown = false;
            return;
        };
        if ed.document.dialog_saved.is_none() {
            ed.document.dialog_saved = Some(Draft::of(ed));
        }
        let title = match dialog {
            DocDialog::Types => t("Family Types"),
            DocDialog::Category => t("Family Category and Parameters"),
        };
        let base = Arc::clone(&self.session.model);
        let units = base.units;
        let (mut apply, mut ok, mut cancel) = (false, false, false);
        let width = if dialog == DocDialog::Category { 560.0 } else { 1000.0 };
        let r = Modal::new(UiId::unique(("family-dialog", dialog as u8)), title).icon(crate::icons::Icon::FamilyTypes).width(width).show(
            ctx,
            |ui| {
                crate::popup::body(ui, |ui| match dialog {
                    DocDialog::Types => super::types_dialog::body(ed, ui, &base, materials, self.show_units),
                    DocDialog::Category => category_body(ed, ui, units),
                });
                crate::popup::footer(ui, |ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ok = ui.add(crate::popup::primary(t("OK"))).clicked();
                        cancel = ui.button(t("Cancel")).clicked();
                        apply = ui.button(t("Apply")).clicked();
                    });
                });
            },
        );
        if dialog == DocDialog::Types {
            // Name and Parameter Properties, over Family Types.
            super::types_dialog::over(ctx, ed, &base);
            let browse = ed.types_dialog.picture_browse();
            self.browse_picture(ctx, browse);
        }
        // A formula that doesn't read is refused, as Revit's Family Types refuses it, with T9's words; Cancel still goes back.
        if (ok || apply)
            && !cancel
            && dialog == DocDialog::Types
            && let Some(why) = ed.formula_refusal()
        {
            ed.refuse_types(why);
            (ok, apply) = (false, false);
        }
        // Values a type's dimensions can't hold (a labelled length of 0): "Constraints are not satisfied", over the dialog.
        if (ok || apply) && !cancel && dialog == DocDialog::Types && ed.constraints_refusal(ok) {
            (ok, apply) = (false, false);
        }
        // Options the `family` command would refuse (an OmniClass number that isn't one), said in the dialog, which stays open.
        if (ok || apply)
            && !cancel
            && dialog == DocDialog::Category
            && let Some(why) = ed.options_refusal()
        {
            ed.document.options_refused = Some((Draft::of(ed), why));
            (ok, apply) = (false, false);
        }
        // Asked once: the Escape it reads is spent.
        let cancel = cancel || r.should_close();
        let closing = cancel || ok;
        if closing {
            ed.types_closed();
            ed.document.options_refused = None;
            ed.document.category_filter.clear();
            ed.document.category_shown = false;
        }
        if cancel {
            if let Some(saved) = ed.document.dialog_saved.take() {
                saved.restore(ed);
            }
            ed.dialog = None;
        } else if ok {
            ed.dialog = None;
            ed.document.dialog_saved = None;
        } else if apply {
            ed.document.dialog_saved = Some(Draft::of(ed));
        }
    }
}

/// Family Category and Parameters' body, as Revit's: the family's name; Family Category, the categories in a list under a
/// filter, the family's picked; Family Parameters, a table of Parameter and Value (its options, `options.rs`, and a door's or a
/// window's Operation); then what Apply or OK was refused for, or why the draft can't be tried.
fn category_body(ed: &mut FamilyEditor, ui: &mut Ui, units: Units) {
    let h = ui.spacing().interact_size.y;
    Grid::new("family-category").num_columns(2).spacing(vec2(12.0, 6.0)).show(ui, |ui| {
        let l = ui.label(t("Family name"));
        ui.add_sized([260.0, h], TextEdit::singleline(&mut ed.name)).labelled_by(l.id);
        ui.end_row();
    });
    ui.add_space(8.0);
    crate::style::section(ui, t("Family Category"));
    ui.horizontal(|ui| {
        let l = ui.label(t("Filter"));
        let field = TextEdit::singleline(&mut ed.document.category_filter).hint_text(t("Search…"));
        ui.add_sized([260.0, h], field).labelled_by(l.id);
    });
    let filter = ed.document.category_filter.trim().to_lowercase();
    // The list scrolls to the family's category when the dialog opens.
    let first = !std::mem::replace(&mut ed.document.category_shown, true);
    Frame::new().stroke(Stroke::new(1.0, pal().border)).inner_margin(Margin::same(4)).show(ui, |ui| {
        ScrollArea::vertical().id_salt("family-category-list").max_height(150.0).auto_shrink([false, true]).show(ui, |ui| {
            ui.with_layout(Layout::top_down_justified(Align::Min), |ui| category_list(ed, ui, &filter, first));
        });
    });
    ui.add_space(8.0);
    crate::style::section(ui, t("Family Parameters"));
    // The table as wide as the dialog: the names' column, the values' the rest.
    const NAME_W: f32 = 230.0;
    let value_w = (ui.available_width() - NAME_W - 12.0).max(160.0);
    Grid::new("family-parameters").num_columns(2).striped(true).spacing(vec2(12.0, 4.0)).min_col_width(NAME_W).show(ui, |ui| {
        ui.label(RichText::new(t("Parameter")).strong());
        ui.label(RichText::new(t("Value")).strong());
        ui.end_row();
        let arrows = ed.has_flip_arrows();
        super::options::rows(ui, &mut ed.options, ed.category, arrows, units, "family-category-dialog", value_w);
        if ed.category.hosted() {
            let l = ui.label(t("Operation"));
            let shown = ed.operation.map_or(t("(none)"), |op| t(op.label()));
            let c = ComboBox::from_id_salt("family-operation").selected_text(shown).width(value_w).show_ui(ui, |ui| {
                if ui.selectable_label(ed.operation.is_none(), t("(none)")).clicked() {
                    ed.operation = None;
                }
                // A window offers no gate's operation, which the family would refuse.
                for op in Operation::ALL.into_iter().filter(|op| ed.category != Category::Window || !op.industrial()) {
                    if ui.selectable_label(ed.operation == Some(op), t(op.label())).clicked() {
                        ed.operation = Some(op);
                    }
                }
            });
            c.response.labelled_by(l.id);
            ui.end_row();
        }
    });
    // Said in the dialog: the view's would be under it.
    let refused = ed.document.options_refused.as_ref().filter(|(d, _)| *d == Draft::of(ed)).map(|(_, w)| w.clone());
    if refused.is_none() {
        ed.document.options_refused = None;
    }
    if let Some(p) = refused.or_else(|| ed.problem().map(str::to_string)) {
        ui.add_space(6.0);
        ui.label(RichText::new(p).color(pal().error));
    }
}

/// Family Category and Parameters' list: the categories `filter` keeps, the family's picked; scrolled to it when the dialog
/// opens (`first`).
fn category_list(ed: &mut FamilyEditor, ui: &mut Ui, filter: &str, first: bool) {
    let mut any = false;
    for c in CATEGORIES {
        let label = category_label(c);
        if !filter.is_empty() && !label.to_lowercase().contains(filter) {
            continue;
        }
        any = true;
        let r = ui.selectable_label(ed.category == c, &label);
        if first && ed.category == c {
            r.scroll_to_me(Some(Align::Center));
        }
        if r.clicked() {
            let was = std::mem::replace(&mut ed.category, c);
            ed.category_changed(was);
        }
    }
    if !any {
        ui.label(RichText::new(t("Nothing matches the search.")).color(pal().muted));
    }
}

/// Revit's Preview Visibility: the view control bar's toggle and the banner over the view while it is on.
const PREVIEW_VISIBILITY: &str = msg!("Preview Visibility");

/// Placement Plane's first entry: a plane picked in the view.
const PICK: &str = msg!("Pick…");

/// The work planes a family offers, as Placement Plane lists them: the family's planes (its datums, its named planes, its
/// reference lines' faces: `Planes::listed`), then each point's three planes.
pub(crate) fn work_planes(d: &bimcraft_core::adaptive::Definition, planes: bimcraft_core::family::Planes) -> Vec<(WorkPlane, String)> {
    let mut out: Vec<(WorkPlane, String)> =
        planes.listed().into_iter().map(|(r, label)| (WorkPlane::Plane(r), t(&label).to_string())).collect();
    for n in d.nodes.iter().filter(|n| matches!(n.operation, bimcraft_core::adaptive::Operation::Point { .. })) {
        for (plane, name) in [(Plane::Xy, "XY"), (Plane::Xz, "XZ"), (Plane::Yz, "YZ")] {
            let label = tf("{} : {} plane", &[if n.name.is_empty() { &n.id } else { &n.name }, name]);
            out.push((WorkPlane::Point { point: n.id.clone(), plane }, label));
        }
    }
    out
}

/// A profile's Create tab's Detail panel, as Revit's Profile template has it: Line, which draws in the Subcategory chosen
/// beside it (Profiles, the outline a sweep builds, or Symbolic Profile Lines, drawn where a sweep is cut square and never
/// built), and Detail Component and Detail Group, greyed until BIMCraft has them.
fn profile_detail_panel(ui: &mut Ui, ed: &mut FamilyEditor) {
    ribbon::panel(ui, msg!("Detail"), |ui| {
        let symbolic = profile_subcategory(ui);
        let drawing = if symbolic { ed.drawing_lines() } else { ed.sketching() };
        let tip = msg!("Line: draw lines in the plan, in the Subcategory beside it: profile lines, or symbolic profile lines");
        if big_button(ui, Icon::Line, msg!("Line"), drawing, tip).clicked() {
            ed.profile_line(symbolic);
        }
        crate::stacked(ui, |ui| {
            let on = subcategory_choice(ui, "profile-line-subcategory", symbolic);
            if on != symbolic {
                ui.data_mut(|d| d.insert_temp(UiId::unique("profile-line-subcategory"), on));
            }
        });
        later(ui, Icon::Component, msg!("Detail Component"));
        later(ui, Icon::DetailGroup, msg!("Detail Group"));
    });
}

/// A profile's Text panel: a note clicked into its plan, for whoever edits the profile. A sweep's section draws its lines,
/// never its notes.
fn profile_text_panel(ui: &mut Ui, ed: &mut FamilyEditor) {
    ribbon::panel(ui, msg!("Text"), |ui| {
        use super::views::SymbolKind;
        let drawing = ed.views.symbol.as_ref().is_some_and(|d| d.kind == SymbolKind::Text);
        let tip =
            msg!("Text: click where a note goes in the profile's plan, then type it in Properties; a sweep's section doesn't draw it");
        if big_button(ui, Icon::Text, "Text", drawing, tip).clicked() {
            ed.start_symbol_draw(SymbolKind::Text);
        }
    });
}

/// Whether the profile's Line draws symbolic profile lines (the Subcategory on its Detail panel), for the session.
pub(super) fn profile_subcategory(ui: &Ui) -> bool {
    ui.data(|d| d.get_temp::<bool>(UiId::unique("profile-line-subcategory"))).unwrap_or(false)
}

/// The Subcategory drop-down, labelled, showing `symbolic`'s: the one chosen.
fn subcategory_choice(ui: &mut Ui, salt: &str, symbolic: bool) -> bool {
    let label = ui.label(t("Subcategory:"));
    let mut on = symbolic;
    ComboBox::from_id_salt(salt)
        .selected_text(t(subcategory_name(on)))
        .width(150.0)
        .show_ui(ui, |ui| {
            for choice in [false, true] {
                ui.selectable_value(&mut on, choice, t(subcategory_name(choice)));
            }
        })
        .response
        .labelled_by(label.id);
    on
}

/// The Subcategory drop-down of lines selected: `kind` what they are (symbolic or not; none, both kinds, shown blank).
/// The kind picked, if one was.
fn subcategory_pick(ui: &mut Ui, salt: &str, kind: Option<bool>) -> Option<bool> {
    let label = ui.label(t("Subcategory:"));
    let mut picked = None;
    ComboBox::from_id_salt(salt)
        .selected_text(kind.map(|k| t(subcategory_name(k))).unwrap_or(""))
        .width(150.0)
        .show_ui(ui, |ui| {
            for choice in [false, true] {
                if ui.selectable_label(kind == Some(choice), t(subcategory_name(choice))).clicked() {
                    picked = Some(choice);
                }
            }
        })
        .response
        .labelled_by(label.id);
    picked
}

/// A profile line's subcategory as Revit names it: Profiles, the outline, or Symbolic Profile Lines.
pub(super) fn subcategory_name(symbolic: bool) -> &'static str {
    if symbolic { msg!("Symbolic Profile Lines") } else { msg!("Profiles") }
}

/// A profile's lines selected, as Revit's Modify | Lines offers them: their Subcategory, which moves them to the other
/// kind, and Convert Lines, which does the same; `outline`, the outline (else the symbol `symbol`).
fn profile_lines_panels(ui: &mut Ui, ed: &mut FamilyEditor, base: &Arc<Model>) -> Option<Result<(u64, u64), String>> {
    let lines = ed.lines_selected()?;
    // Which kind the lines are: blank while both are selected, as Revit's drop-down is for a mixed selection.
    let kind = match (lines.outline.is_some(), lines.symbols.is_empty()) {
        (true, true) => Some(false),
        (false, false) => Some(true),
        _ => None,
    };
    let (mut convert, mut to) = (false, None);
    // Kept whole as the tab makes room: a folded drop-down would hide which kind the lines are.
    ribbon::kept(ui, msg!("Subcategory"), |ui| {
        crate::stacked(ui, |ui| to = subcategory_pick(ui, "profile-lines-subcategory", kind).filter(|s| Some(*s) != kind));
    });
    let mut edit = false;
    ribbon::panel(ui, msg!("Edit"), |ui| {
        let tip = msg!(
            "Convert Lines: profile lines become symbolic profile lines (drawn where a sweep is cut square, never built), and symbolic ones profile lines"
        );
        convert |= big_button(ui, Icon::ConvertLines, msg!("Convert Lines"), false, tip).clicked();
        if lines.outline.is_some() {
            let tip = msg!("Edit Lines: draw the profile's lines again in a sketch, Finish making them its outline");
            // With its name under it, as Convert Lines beside it: a bare line icon said nothing of what it does.
            edit = big_button(ui, Icon::Line, msg!("Edit Lines"), false, tip).clicked();
        }
    });
    if lines.outline.is_some() {
        visibility_panel(ui, ed, super::visibility::Target::Form(0));
    }
    if edit && let Err(e) = ed.edit_form_sketch(0) {
        return Some(Err(e));
    }
    // A Subcategory chosen converts the lines of the other kind alone; Convert Lines, every line selected.
    let lines = match to {
        Some(true) => super::LinesOf { outline: lines.outline, symbols: Vec::new() },
        Some(false) => super::LinesOf { outline: None, symbols: lines.symbols },
        None if convert => lines,
        None => return None,
    };
    Some(ed.convert_lines(base, &lines))
}

/// A profile's lines' Properties, the outline's among them or several: Revit's Lines (n), their Subcategory, the outline's
/// Visibility Settings.
fn profile_lines_properties(ui: &mut Ui, ed: &mut FamilyEditor, lines: &super::LinesOf) {
    let outline = match &lines.outline {
        Some(picked) if picked.is_empty() => ed.forms.first().map_or(0, |f| f.original.sketch.len()),
        Some(picked) => picked.len(),
        None => 0,
    };
    selector(ui, Icon::Line, &tf("Lines ({})", &[&(outline + lines.symbols.len()).to_string()]));
    ui.add_space(6.0);
    let mut edit_visibility = false;
    if lines.outline.is_some() {
        group(ui, msg!("Graphics"), |ui| {
            let l = ui.label(t("Visibility/Graphics Overrides"));
            let tip = msg!("Family Element Visibility Settings: the views and detail levels it is drawn in");
            edit_visibility = ui.button(t("Edit…")).labelled_by(l.id).on_hover_text(t(tip)).clicked();
            ui.end_row();
        });
    }
    group(ui, msg!("Identity Data"), |ui| {
        let l = ui.label(t("Subcategory"));
        let kind = match (lines.outline.is_some(), lines.symbols.is_empty()) {
            (true, true) => t("Profiles"),
            (false, false) => t("Symbolic Profile Lines"),
            _ => "",
        };
        ui.label(kind).labelled_by(l.id);
        ui.end_row();
    });
    if edit_visibility {
        ed.open_visibility(super::visibility::Target::Form(0));
    }
}

/// A tool Revit's family editor has and BIMCraft does not yet: where Revit has it, greyed.
fn later(ui: &mut Ui, icon: Icon, label: &str) {
    ui.add_enabled_ui(false, |ui| big_button(ui, icon, label, false, msg!("Not in BIMCraft yet")));
}

/// Where a point of the family's axes shows on `pane`, the {3D} picture `size` pixels wide drawn through `cam` and stretched over
/// it; none behind the eye.
fn on_pane(cam: bimcraft_core::view3d::Camera, size: [u32; 2], pane: Rect) -> impl Fn([f64; 3]) -> Option<egui::Pos2> {
    move |q| {
        let (x, y, _) = cam.project(q);
        let (sx, sy) = (pane.width() / size[0].max(1) as f32, pane.height() / size[1].max(1) as f32);
        (x.is_finite() && y.is_finite()).then(|| pane.min + vec2(x as f32 * sx, y as f32 * sy))
    }
}

/// Create > Connectors: one Connector button whose list places a pipe, power, switch, data or earthing connector.
fn connectors_panel(ui: &mut Ui, ed: &mut FamilyEditor) {
    ribbon::panel(ui, msg!("Connectors"), |ui| {
        let tip = msg!("Connector: a pipe, power, switch, data or earthing connector, where the family joins a system");
        let r = big_button(ui, Icon::Connector, msg!("Connector"), false, tip);
        ribbon::choices(ui, &r, false, |ui| {
            for (kind, label, tip) in super::connectors::KINDS {
                if ui.button(t(label)).on_hover_text(t(tip)).clicked() {
                    ed.add_connector(kind);
                    ui.close();
                }
            }
        });
    });
}

/// The Annotate tab's Control panel, beside the plan's other symbols: a flip arrow for each way, placed by a click in the plan,
/// one of a kind.
fn control_panel(ui: &mut Ui, ed: &mut FamilyEditor) {
    use super::views::SymbolKind;
    use bimcraft_core::flips::FlipWay;
    ribbon::panel(ui, msg!("Control"), |ui| {
        let on = ed.views.symbol.as_ref().is_some_and(|d| matches!(d.kind, SymbolKind::Flip(_)));
        let tip = msg!(
            "Flip Arrow: an arrow that turns the family over in a project, shown while it is selected and never printed. Click where it goes in the plan"
        );
        let r = big_button(ui, Icon::FlipArrow, msg!("Flip Arrow"), on, tip);
        ribbon::choices(ui, &r, on, |ui| {
            for way in [FlipWay::Hand, FlipWay::Facing] {
                let has = ed.flip_arrow(way).is_some();
                let button = ui.add_enabled(!has, egui::Button::new(t(super::flip_label(way))));
                if button.on_disabled_hover_text(t("The family has this arrow already.")).clicked() {
                    ed.start_symbol_draw(SymbolKind::Flip(way));
                    ui.close();
                }
            }
        });
    });
}

/// The same, a small button.
fn later_small(ui: &mut Ui, icon: Icon, label: &str) {
    ui.add_enabled_ui(false, |ui| crate::small_button(ui, icon, label, false, msg!("Not in BIMCraft yet")));
}

/// Revit's Draw panel: what a line is (Model, Reference, Plane) over the gallery of what draws, Line and Point Element working.
fn draw_panel(ui: &mut Ui, ed: &mut FamilyEditor) {
    ribbon::panel(ui, msg!("Draw"), |ui| {
        crate::stacked(ui, |ui| {
            crate::stacked_button(ui, Icon::Line, msg!("Model"), true, msg!("Model: lines drawn are model lines"));
            ui.add_enabled_ui(false, |ui| {
                crate::stacked_button(ui, Icon::PickLines, msg!("Reference"), false, msg!("Not in BIMCraft yet"))
            });
            ui.add_enabled_ui(false, |ui| crate::stacked_button(ui, Icon::Level, msg!("Plane"), false, msg!("Not in BIMCraft yet")));
        });
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                let line = matches!(ed.modeller.tool, Draw::Line(_));
                let tip = msg!("Line (LI): click points, or the work plane, in turn; the first again closes a profile");
                if crate::small_button(ui, Icon::Line, "Line", line, tip).clicked() {
                    ed.modeller.tool = Draw::Line(Vec::new());
                    ed.last_tool = None;
                }
                later_small(ui, Icon::Rectangle, "Rectangle");
                later_small(ui, Icon::Inscribed, msg!("Inscribed Polygon"));
                later_small(ui, Icon::Circle, "Circle");
            });
            ui.horizontal(|ui| {
                later_small(ui, Icon::CentreArc, msg!("Center-ends Arc"));
                later_small(ui, Icon::Spline, "Spline");
                later_small(ui, Icon::Ellipse, "Ellipse");
                later_small(ui, Icon::FitSpline, msg!("Spline Through Points"));
            });
            ui.horizontal(|ui| {
                let tip = msg!("Point Element: click the work plane for a reference point, or a line for one hosted on it");
                if crate::small_button(ui, Icon::PointElement, msg!("Point Element"), ed.modeller.tool == Draw::Point, tip).clicked() {
                    ed.modeller.tool = Draw::Point;
                    ed.last_tool = None;
                }
                later_small(ui, Icon::PickLines, msg!("Pick Lines"));
                later_small(ui, Icon::PickFaces, msg!("Pick Faces"));
            });
        });
    });
}

/// Revit's Work Plane panel: Set (a plane picked in the view, as Placement Plane's Pick), Show (the work plane drawn).
fn work_plane_panel(ui: &mut Ui, ed: &mut FamilyEditor) {
    ribbon::panel(ui, msg!("Work Plane"), |ui| {
        let tip = msg!("Set: the work plane, a plane picked in the view (a point's, the level or a reference plane)");
        if big_button(ui, Icon::WorkPlane, msg!("Set"), ed.modeller.picking_plane, tip).clicked() {
            ed.modeller.picking_plane = true;
        }
        crate::stacked(ui, |ui| {
            let tip = msg!("Show: the work plane drawn, tinted, with a grid on it");
            if crate::stacked_button(ui, Icon::ShowWorkPlane, msg!("Show"), ed.modeller.show_work_plane, tip).clicked() {
                ed.modeller.show_work_plane = !ed.modeller.show_work_plane;
            }
            ui.add_enabled_ui(false, |ui| crate::stacked_button(ui, Icon::View3D, msg!("Viewer"), false, msg!("Not in BIMCraft yet")));
        });
    });
}

/// Work Plane on the Create tab of a family that isn't adaptive: Set opens Revit's Work Plane dialog for the view's work plane
/// (T12: Name, Pick a plane, Pick a line, Go To View); Show tints it.
fn views_work_plane_panel(ui: &mut Ui, ed: &mut FamilyEditor) {
    ribbon::panel(ui, msg!("Work Plane"), |ui| {
        let tip = msg!("Set: the view's work plane, by name or picked in the view (the Work Plane dialog)");
        let on = ed.views.dialog.is_some() || ed.views.picking.is_some();
        if big_button(ui, Icon::WorkPlane, msg!("Set"), on, tip).clicked() {
            ed.open_work_plane_dialog(super::work_plane::Target::View);
        }
        crate::stacked(ui, |ui| {
            let tip = msg!("Show: the view's work plane, tinted");
            if crate::stacked_button(ui, Icon::ShowWorkPlane, msg!("Show"), ed.views.show_work_plane, tip).clicked() {
                ed.views.show_work_plane = !ed.views.show_work_plane;
            }
        });
    });
}

/// The family's Identity Data in Properties: its name, typed, and its category.
fn identity(ui: &mut Ui, name: &mut String, category: &str) {
    group(ui, msg!("Identity Data"), |ui| {
        let l = ui.label(t("Family name"));
        ui.add(TextEdit::singleline(name).desired_width(f32::INFINITY)).labelled_by(l.id);
        ui.end_row();
        ui.label(t("Category"));
        ui.label(category);
        ui.end_row();
    });
}

/// The family's Other group in Properties, as Revit's: its options (`options.rs`), edited in the draft. What the `family`
/// command would refuse of them is why the draft can't be tried, which the view says (Properties, for an adaptive family).
fn other(ui: &mut Ui, ed: &mut FamilyEditor, units: Units) {
    let category = ed.category;
    let w = (ui.available_width() / 2.0 - 16.0).max(60.0);
    let arrows = ed.has_flip_arrows();
    group(ui, msg!("Other"), |ui| super::options::rows(ui, &mut ed.options, category, arrows, units, "family-properties-other", w));
}

/// Where Properties names what it shows, as Revit's type selector does: an icon and the name, on a box of its own.
pub(super) fn selector(ui: &mut Ui, icon: Icon, what: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 50.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 3.0, pal().bar);
    p.rect_stroke(rect, 3.0, Stroke::new(1.0, pal().border), StrokeKind::Inside);
    let swatch = Rect::from_min_size(rect.min + vec2(5.0, 5.0), vec2(40.0, 40.0));
    crate::icons::paint(p, icon, swatch.shrink(6.0), pal().icon);
    p.text(rect.left_center() + vec2(54.0, 0.0), Align2::LEFT_CENTER, what, FontId::proportional(14.0), pal().text);
}

/// A group of Properties as Revit's palette has one: its header, folding, over rows of a label and a value.
pub(crate) fn group(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui)) {
    wide_group(ui, title, |ui| {
        let half = ((ui.available_width() + 12.0) / 2.0 - 12.0).max(60.0);
        ui.ctx().data_mut(|w| w.insert_temp(UiId::unique("family-group-column"), half));
        Grid::new(UiId::unique(("family-group", title))).num_columns(2).striped(true).min_col_width(half).max_col_width(half).show(ui, add);
    });
}

/// A group whose rows take the palette's whole width, each laid out as it needs.
pub(crate) fn wide_group(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui)) {
    let key = UiId::unique(("family-group", title));
    let open = ui.ctx().data(|w| w.get_temp::<bool>(key)).unwrap_or(true);
    if group_header(ui, t(title), open) {
        ui.ctx().data_mut(|w| w.insert_temp(key, !open));
    }
    if open {
        Frame::new().inner_margin(Margin { left: 8, right: 4, top: 2, bottom: 4 }).show(ui, add);
    }
}

/// Revit's Visibility panel on a form's or a nested instance's contextual tab: Visibility Settings opens Family Element
/// Visibility Settings for it (F8).
fn visibility_panel(ui: &mut Ui, ed: &mut FamilyEditor, target: super::visibility::Target) {
    ribbon::panel(ui, msg!("Visibility"), |ui| {
        let tip = msg!(
            "Visibility Settings: the views it is drawn in (Plan/RCP, Front/Back, Left/Right, only when cut) and at which detail levels"
        );
        if big_button(ui, Icon::Visibility, msg!("Visibility Settings"), false, tip).clicked() {
            ed.open_visibility(target);
        }
    });
}

impl BimApp {
    /// The family's {3D} in `pane`, drawn as the project's 3D view is (`orbit.rs`): its scene and mesh made on the document's own
    /// worker, its picture on the card or the processor, and turned, panned and zoomed by the hand, the wheel, the 3D mouse, the
    /// triad and the ViewCube. A click selects the form or the nested instance under it (the connectors' symbols first, which lie
    /// over it), and on nothing lets the selection go, as in Revit and the project's 3D view; the pointer over one lights it
    /// first (T11). A double click on a form sketches it again, as Edit Extrusion or Edit Revolve does (F5).
    fn family_3d(&mut self, ui: &mut Ui, ed: &mut FamilyEditor, pane: Rect, accepts_input: bool) {
        #[cfg(test)]
        {
            ed.views.drawn = Some(pane);
        }
        let response = canvas_response(ui, pane, UiId::unique("family-preview"), accepts_input);
        self.canvas.track(ui, &response);
        // The triad or the view house (Settings says which: the triad unless the user picks the house) in the canvas's top right
        // corner, where the project's stands, laid over the view so a click on it is its own. Its menu orients the view to the
        // family's own views. Untiled, the canvas runs up over the Options Bar's row to the ribbon, as the project's 3D view's.
        let canvas = if ed.views.tiled { pane } else { pane.with_min_y(self.pane.top().min(pane.top())) };
        let gizmo_at = crate::view_house::Nav { canvas, corner: self.under_options(canvas, canvas.right_top() + egui::vec2(-6.0, 14.0)) };
        let gizmo = self.gizmos.family;
        ed.orbit.gizmo = gizmo;
        let off_gizmo = move |p: &egui::Pos2| !crate::view_house::on_gizmo(gizmo, gizmo_at, *p);
        let device = self.space_mouse.as_ref().and_then(crate::spacemouse::SpaceMouse::motion);
        let menu = || crate::view_house::Menu { perspective: None, views: crate::view_house::family_views(), gizmo, ..Default::default() };
        let input = ed.orbit.input(ui, pane, &response, gizmo_at, device, &menu);
        let base = Arc::clone(&self.session.model);
        ed.stage_3d(&base);
        let p = ui.painter_at(pane);
        let Some((model, scene_key)) = ed.scene3d.as_ref().map(|s| (Arc::clone(&s.model), s.key)) else {
            ed.views.clear_stack();
            p.rect_filled(pane, 0.0, crate::canvas::color(bimcraft_core::render::PAPER));
            return;
        };
        // On the card, unless the project's 3D view floats beside it: the card's picture is one, which that view draws in the same
        // frame.
        let card_ready = !self.floats(crate::Sheet::View3D) && self.card.ready().is_some();
        let (w, h) = input.size;
        // Fitted and not moved since, the view fits itself again as its pane settles or is resized.
        if ed.orbit.fitted.is_some_and(|at| at != (w, h)) {
            (ed.orbit.camera, ed.orbit.fitted) = (None, None);
        }
        if !ed.orbit.prepare(ui.ctx(), &model, (w, h), None, card_ready) {
            ed.views.clear_stack();
            let error = ed.orbit.loading_error.clone();
            ed.orbit.wait(ui.ctx(), &p, &self.card, pane, error.as_deref().unwrap_or(t("Building 3D view…")), error.is_some());
            return;
        }
        if let Some(error) = ed.orbit.prepare_fit(ui.ctx(), &model) {
            self.status = Status { text: crate::lang::tf("Could not fit the 3D view: {}", &[&error]), error: true, folders: Vec::new() };
        }
        let (Some((_, scene)), Some(camera)) = (ed.orbit.scene.clone(), ed.orbit.camera) else {
            ed.views.clear_stack();
            return;
        };
        let look = bimcraft_core::graphics::Look::of_3d(&model);
        let fresh = ed.orbit.shows(&model);
        let cam = ed.orbit.zoom(ui.ctx(), &input, camera.sized(w, h, None), fresh.then_some(&*scene));
        // The view house: a zone clicked looks at the family from there and a drag orbits it (`navigate`, below); Home is
        // Revit's default 3D view; its menu fits, orients to the family's views and colours it.
        {
            use crate::view_house::{Ask as House, Target};
            match input.house {
                Some(House::Home) => ed.orbit.home(None),
                Some(House::Fit) => ed.orbit.fit(),
                Some(House::Orient(Target::Look(azimuth, elevation))) => ed.orbit.turn_to(cam, azimuth, elevation),
                Some(House::Colours) => self.house_colours_open = true,
                Some(House::Gizmo(gizmo)) => self.gizmos.family = gizmo,
                _ => {}
            }
        }
        // Tab's chain of reference lines in {3D}: their real 3D ends, projected as the picture shows them.
        if ed.views.chain_view.is_some() {
            ed.views.chain_clear();
        }
        let selecting = accepts_input && ed.free_selection() && fresh;
        let tab = selecting && response.hovered() && !ui.ctx().text_edit_focused() && ui.input(|i| i.key_pressed(egui::Key::Tab));
        let shift = ui.input(|i| i.modifiers.shift);
        let chain_lines: Vec<bimcraft_core::chain::ChainLine<Picked, [f64; 3]>> = if selecting && (tab || ed.views.chain_active) {
            ed.lines
                .iter()
                .filter(|l| ed.selecting.pins || !l.pinned)
                .filter_map(|l| {
                    Some(bimcraft_core::chain::ChainLine {
                        key: Picked::Line(l.guid),
                        ends: bimcraft_core::chain::ChainEnds::of_segment(l.start, l.end)?,
                    })
                })
                .collect()
        } else {
            Vec::new()
        };
        let line_under: Vec<Picked> = input
            .hover
            .map(|at| {
                let ppp = f64::from(input.ppp);
                let (cx, cy) = (f64::from(at.x - pane.min.x) * ppp, f64::from(at.y - pane.min.y) * ppp);
                let reach = f64::from(crate::canvas::PICK) * ppp;
                let mut near: Vec<(Picked, f64)> = Vec::new();
                for line in &chain_lines {
                    let Some([a, b]) = cam.in_front(line.ends.a, line.ends.b) else { continue };
                    let (x1, y1, _) = cam.project(a);
                    let (x2, y2, _) = cam.project(b);
                    if !(x1.is_finite() && y1.is_finite() && x2.is_finite() && y2.is_finite()) {
                        continue;
                    }
                    let d = crate::sketch3d::to_segment(
                        egui::Pos2::new(cx as f32, cy as f32),
                        egui::Pos2::new(x1 as f32, y1 as f32),
                        egui::Pos2::new(x2 as f32, y2 as f32),
                    );
                    if f64::from(d) <= reach {
                        near.push((line.key, f64::from(d)));
                    }
                }
                near.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
                near.into_iter().map(|(key, _)| key).collect()
            })
            .unwrap_or_default();
        if ed.views.chain_active {
            let members = ed.views.chain_members();
            if !selecting
                || !line_under.iter().any(|p| members.contains(p))
                || (!ed.selecting.pins && members.iter().any(|p| ed.is_pinned(*p)))
            {
                ed.views.chain_clear();
            }
        }
        if tab {
            if ed.views.chain_active {
                ed.views.chain_advance(shift);
            } else if !line_under.is_empty() {
                let list = crate::chain::candidates3d(&line_under, 64, |_| chain_lines.clone());
                ed.views.chain_start3d(list, shift);
            }
            let n = ed.views.chain_members().len();
            if n > 1 {
                ed.views.said = Some(crate::chain::status(n, false));
            }
        }
        // A selected form's handles, where the view shows them as the hand found it: a press on one holds it, and the
        // drag is the handle's, not the view's.
        ed.keep_3d(ui.ctx().cumulative_pass_nr());
        let before = on_pane(cam, [w, h], pane);
        let handles = ed.handles_3d_on(&before, &cam);
        let on_handle = |p: egui::Pos2| {
            handles
                .iter()
                .filter(|(at, ..)| at.distance(p) <= super::handles3d::REACH)
                .min_by(|a, b| a.0.distance(p).total_cmp(&b.0.distance(p)))
        };
        if response.drag_started_by(egui::PointerButton::Primary)
            && !ed.sketching()
            && let Some(press) = ui.input(|i| i.pointer.press_origin()).filter(off_gizmo)
            && let Some((from, per_mm, h)) = on_handle(press)
            && let Err(e) = ed.grab_3d(h, (press, *from), *per_mm, ui.ctx().cumulative_pass_nr())
            && !e.is_empty()
        {
            self.status = Status { text: e, error: true, folders: Vec::new() };
        }
        // While sketching, a drag from a picked line's end drags it rather than turn the view.
        let gripped = ed.sketch.as_ref().is_some_and(|s| s.sketch.drag.is_some()) || ed.holding_3d();
        let quick = self.canvas.quick();
        let nav = ed.orbit.navigate(ui, &response, &input, cam, gripped, false, quick, fresh.then_some(&*scene));
        let cam = nav.cam;
        if cam != camera.sized(w, h, None) {
            ed.orbit.fitted = None;
        }
        let size = [w, h];
        let project = on_pane(cam, size, pane);
        let owner_at = |ed: &FamilyEditor, at| ed.orbit.hit(&input, &cam, at).map(|hit| hit.id);
        let marks = ed.connector_marks();
        // A Modify tool in hand: a click is a point of its, on the work plane, and selects nothing.
        let mut tool_click = None;
        if !selecting {
            ed.views.clear_stack();
        }
        if !accepts_input || ed.sketching() || !fresh {
            ed.views.hover3d = None;
            ed.connector_hover = None;
        } else if ed.views.cutting.is_some() {
            // Cut, Join and their undoing tools (FE-16b): the form clicked in the picture; a void is picked from the forms list.
            ed.views.hover3d = None;
            ed.connector_hover = None;
            let click = response.clicked().then(|| response.interact_pointer_pos()).flatten().or(self.canvas.quick_press());
            if let Some(p) = click.filter(off_gizmo)
                && let Some(shown) = ed.orbit.pick_camera(&model, input.size)
            {
                let part = ed.orbit.hit(&input, &shown, p).and_then(|hit| ed.scene3d.as_ref()?.part.get(&hit.id).copied());
                let form = match part {
                    Some(bimcraft_core::family::views::Part::Form(i)) => Some(i),
                    _ => None,
                };
                match ed.cutting_click(form) {
                    Some(Ok(said)) if !said.is_empty() => self.status = Status { text: said, error: false, folders: Vec::new() },
                    Some(Err(e)) => self.status = Status { text: e, error: true, folders: Vec::new() },
                    _ => {}
                }
            }
        } else if ed.views.painting.is_some() {
            // Paint and Remove Paint: the face clicked of a form, by its key in the family.
            ed.views.hover3d = None;
            ed.connector_hover = None;
            let click = response.clicked().then(|| response.interact_pointer_pos()).flatten().or(self.canvas.quick_press());
            if let Some(p) = click.filter(off_gizmo)
                && let Some(shown) = ed.orbit.pick_camera(&model, input.size)
            {
                let family = ed.family().ok();
                let face = ed.orbit.surface_at(&input, &shown, p, Some(&scene)).and_then(|under| {
                    let staged = ed.scene3d.as_ref()?;
                    let bimcraft_core::family::views::Part::Form(i) = *staged.part.get(&under.id)? else { return None };
                    let key = staged.model.component_face(under.id, under.at, under.normal)?.face;
                    let Some(bimcraft_core::model::Element::Component(c)) = staged.model.elements.get(under.id) else { return None };
                    Some((i, super::paint::key_back(key, staged.model.families.get(&c.family)?, family.as_ref()?)))
                });
                let names: Vec<String> = self.session.model.materials.keys().cloned().collect();
                let material = ed.paint_material(&names);
                match ed.paint_click(face, material) {
                    Ok(()) => self.status = Status::default(),
                    Err(e) => self.status = Status { text: e, error: true, folders: Vec::new() },
                }
            }
        } else if ed.views.modify.is_some() || ed.views.aligning.is_some() {
            ed.views.hover3d = None;
            ed.connector_hover = None;
            let click = response.clicked().then(|| response.interact_pointer_pos()).flatten().or(self.canvas.quick_press());
            tool_click = click.filter(off_gizmo);
        } else {
            let still = !response.dragged() && ui.input(|i| !i.pointer.any_down());
            let at = input.hover.filter(off_gizmo);
            let pins = ed.selecting.pins;
            let key_at = |at, picture| super::views::StackKey::ThreeD {
                at,
                pane,
                cam,
                scene_key,
                mesh: Arc::as_ptr(&scene) as usize,
                picture,
                pins,
            };
            let hits_at = |ed: &FamilyEditor, at, picture| {
                let connectors = super::connector_marks::pick_all(&marks, &project, at);
                family_hits_3d(ed, connectors, picture, scene.owners_at(&cam, input.px(at), &look))
            };
            if selecting && still {
                if let Some(at) = at {
                    let picture = owner_at(ed, at);
                    let key = key_at(at, picture);
                    if !ed.views.stack_matches(&key) {
                        ed.views.set_stack(key, hits_at(ed, at, picture));
                    }
                    if tab && !ed.views.chain_active {
                        ui.ctx().memory_mut(|m| {
                            if let Some(f) = m.focused() {
                                m.surrender_focus(f);
                            }
                        });
                        ed.views.step_stack(shift);
                    }
                } else {
                    ed.views.clear_stack();
                }
            }
            let lit = ed.lit().filter(|_| still && at.is_some() && !ed.views.chain_active);
            ed.connector_hover = match lit {
                Some(Picked::Connector(i)) => Some(i),
                _ => None,
            };
            ed.views.hover3d = at.filter(|_| still && ed.connector_hover.is_none()).map(|p| (p, cam, part_3d(lit)));
            let click = response.clicked().then(|| response.interact_pointer_pos()).flatten().or(self.canvas.quick_press());
            // The first click can bring up a form handle under the pointer. The second still opens that form's sketch.
            if let Some(at) = click.filter(|p| selecting && off_gizmo(p) && (response.double_clicked() || on_handle(*p).is_none())) {
                let picture = owner_at(ed, at);
                let hit = if ed.views.stack_matches(&key_at(at, picture)) {
                    ed.lit()
                } else {
                    let hits = hits_at(ed, at, picture);
                    if hits == ed.views.stack { ed.lit() } else { hits.first().copied() }
                };
                let members = ed.views.chain_members();
                if !members.is_empty() && line_under.iter().any(|q| members.contains(q)) {
                    ed.selection.apply(&members, super::select_box::How::of(crate::canvas::click_modifiers(ui)));
                } else {
                    ed.click_select(hit, crate::canvas::click_modifiers(ui));
                    if response.double_clicked()
                        && let Some(Picked::Form(i)) = hit
                    {
                        ed.select_form_at(i);
                        if let Err(e) = ed.edit_form_sketch(i) {
                            self.status = Status { text: e, error: true, folders: Vec::new() };
                        }
                    }
                }
                ed.views.chain_clear();
            }
        }
        // The handle held, the pointer read along it; let go, it stays where the drag left it, a step of the history.
        if ed.holding_3d()
            && (response.dragged_by(egui::PointerButton::Primary) || response.drag_stopped_by(egui::PointerButton::Primary))
            && let Some(now) = response.interact_pointer_pos()
            && let Err(e) = ed.drag_3d_to(now)
            && !e.is_empty()
        {
            self.status = Status { text: e, error: true, folders: Vec::new() };
        }
        if (response.drag_stopped() || !ui.input(|i| i.pointer.primary_down()))
            && let Err(e) = ed.let_go_3d()
        {
            self.status = Status { text: e, error: true, folders: Vec::new() };
        }
        // The parameter a handle drags, at its value now.
        if let Some(text) = ed.views.said.take() {
            self.status = Status { text, error: false, folders: Vec::new() };
        }
        // The picture: what is selected and under the pointer tinted, the work plane and a datum selected laid over it.
        let tints = ed.scene3d.as_ref().map(|s| s.tints(&ed.lit_3d())).unwrap_or_default();
        let plane_marks = ed.marks_3d(&model, &cam);
        let look3 = bimcraft_core::graphics::Look::of_3d(&model);
        let boxed = look3.section_box();
        let may_swap = !response.clicked() && !ui.input(|i| i.pointer.any_down() || i.pointer.any_released());
        ed.orbit.refine(ui.ctx(), &model, nav.settled.then_some((cam, boxed)), may_swap, &mut self.card, card_ready);
        let Some((_, scene)) = &ed.orbit.scene else { return };
        let scene = Arc::clone(scene);
        let mesh = match ed.orbit.card_mesh(ui.ctx(), &mut self.card, card_ready) {
            crate::orbit::OnCard::Loading => {
                ed.orbit.wait(ui.ctx(), &p, &self.card, pane, t("Loading 3D view onto the card…"), false);
                return;
            }
            crate::orbit::OnCard::Ready(mesh, failed) => {
                if let Some(status) = failed {
                    self.status = status;
                }
                mesh
            }
        };
        // Half the pixels while the hand, the wheel or the 3D mouse move the camera, as in the project's 3D view.
        let scale = if nav.settled { bimcraft_core::view3d::PictureScale::Full } else { bimcraft_core::view3d::PictureScale::Half };
        // Selection Box: what the box cuts, filled as the project's 3D view fills it, once the worker has cut it.
        let caps = boxed
            .filter(|_| self.cut_fills_3d && look3.style() != bimcraft_core::graphics::VisualStyle::Wireframe)
            .and_then(|cut| ed.orbit.caps_for(ui.ctx(), &model, cut));
        let shot = crate::orbit::Shown {
            model: &model,
            scene: &scene,
            cam,
            tints: &tints,
            marks: &plane_marks,
            dragged: None,
            cut: boxed,
            caps,
            scale,
        };
        if let Some(status) = ed.orbit.paint(ui.ctx(), &p, &mut self.card, mesh.as_ref(), shot) {
            self.status = status;
        }
        // The box's frame, with no grips: Selection Box on another selection makes another.
        if let Some(b) = boxed {
            let at = on_pane(cam, size, pane);
            let plain = (&bimcraft_core::graphics::Override::default(), crate::section_box::Lit::No);
            crate::section_box::draw(&p, &cam, b, false, (None, None), plain, |q| at(q).unwrap_or(egui::pos2(f32::NAN, f32::NAN)));
        }
        // The connectors over it, at their places in the family's axes.
        let lit = (crate::style::canvas_pal().accent, crate::style::canvas_pal().hover);
        let chosen: Vec<usize> = ed
            .selection
            .items()
            .iter()
            .filter_map(|x| if let super::select_box::Picked::Connector(i) = x { Some(*i) } else { None })
            .collect();
        super::connector_marks::paint(&p, &marks, &project, &chosen, ed.connector_hover, lit);
        // The insertion point, where the planes that define the origin cross (O1).
        if let Some(at) = ed.origin_mark() {
            super::origin_mark::paint_3d(&p, &project, at);
        }
        // The selected form's handles over it, where the view shows them now: blue, or grey where they can't be dragged.
        let shown = ed.handles_3d_on(&project, &cam);
        // The one under the pointer a drag takes, lit; a greyed one never is. One held is drawn where the hand has it, lit.
        let held = ed.held_3d();
        let lit = input.hover.filter(|_| held.is_none()).and_then(|p| {
            shown
                .iter()
                .filter(|(at, _, h)| h.blocked.is_none() && at.distance(p) <= super::handles3d::REACH)
                .min_by(|a, b| a.0.distance(p).total_cmp(&b.0.distance(p)))
                .map(|(at, ..)| *at)
        });
        ed.views.lit_handle = lit;
        for (at, along, h) in &shown {
            super::handles3d::paint_arrow(&p, *at, along.normalized(), h.blocked.is_none(), lit == Some(*at));
        }
        if let Some((at, way)) = held {
            super::handles3d::paint_arrow(&p, at, way, true, true);
        }
        ed.views.handles3d_shown = shown.into_iter().map(|(at, _, h)| (at, h)).collect();
        // A form being sketched on its plane, over the picture (F5), with its padlocks.
        if let Some(e) = ed.sketch_in_3d(ui, &response, &p, &cam, size, pane) {
            self.status = Status { text: e, error: true, folders: Vec::new() };
        }
        // A Modify tool in hand, on the work plane.
        if !ed.sketching()
            && let Some(e) = ed.modify_3d(ui, &response, &p, &cam, size, pane, tool_click)
        {
            self.status = Status { text: e, error: true, folders: Vec::new() };
        }
        // Align, on what the picture shows.
        if !ed.sketching()
            && let Some(e) = ed.align_3d(&response, &p, &cam, size, pane, tool_click)
        {
            self.status = Status { text: e, error: true, folders: Vec::new() };
        }
        ed.orbit.nav_draw(&ui.painter_at(canvas), gizmo_at, &cam, &self.house_colours);
    }
}

/// Join into Polyline on the symbols at `of` of family `ed`, all of them when none: what the status bar says of it.
fn join_lines(ed: &mut FamilyEditor, of: &[usize], m: &Model) -> Status {
    let (text, error) = match ed.join_linework(of, m) {
        Ok(0) => (t("Join into Polyline: no two of these lines meet end to end and look the same joined").to_string(), true),
        Ok(fewer) => {
            let (now, most) = (ed.symbols.len(), ed.most_symbols());
            (tf("Join into Polyline: {} symbols fewer, {} of {} now", &[&fewer.to_string(), &now.to_string(), &most.to_string()]), false)
        }
        Err(e) => (e, true),
    };
    Status { text, error, folders: Vec::new() }
}
