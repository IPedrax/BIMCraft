//! The family window's ribbon on `App` (slice 4; the table is `family/ribbon.rs`, the buttons `ui/family/panel/tabs.rs`): the tab shown,
//! and what a button does. The ribbon is the window's one chrome, so every tool of slices 3 to 9 comes in at `family_tool`: its id is in
//! `ribbon::WIRED` and has an arm here, and the arm calls the method the older row's button called.

use bimcraft_core::family::DimKind;
use bimcraft_core::family::forms::FormKind;
use bimcraft_core::graphics::Detail;

use crate::app::App;
use crate::family::adaptive::Draw;
use crate::family::ribbon::{Act, Tab};
use crate::family::scene::Asked;
use crate::family::tools::{Paste, create, modify};
use crate::lang::{t, tf};

/// The form a Create button of id `id` sketches (`void-` before it for the void kind).
fn form_of(id: &str) -> Option<FormKind> {
    Some(match id {
        "extrusion" => FormKind::Extrusion,
        "blend" => FormKind::Blend,
        "revolve" => FormKind::Revolve,
        "sweep" => FormKind::Sweep,
        "swept-blend" => FormKind::SweptBlend,
        _ => return None,
    })
}

impl App {
    /// A tab of the ribbon clicked.
    pub fn family_ribbon_tab(&mut self, tab: Tab) {
        if let Some(doc) = self.families.active_doc_mut() {
            doc.ribbon.show(tab);
        }
    }

    /// The button of list `id` pressed: the list drops down, or goes up when it was down.
    pub fn family_ribbon_list(&mut self, id: &'static str) {
        if let Some(doc) = self.families.active_doc_mut() {
            doc.ribbon.list = if doc.ribbon.list == Some(id) { None } else { Some(id) };
        }
    }

    /// The list that was down goes up: a row of it chosen, or a press outside it.
    pub fn family_ribbon_list_close(&mut self) {
        if let Some(doc) = self.families.active_doc_mut() {
            doc.ribbon.list = None;
        }
    }

    /// A button of the ribbon pressed; `label` is its words, for what is said of a tool that is not in this window yet. Save and Save As
    /// need the system's file dialog, so the window's own handler answers Save when the document has no file (and Load Family, and the
    /// system clipboard Copy and Cut fill). True when it did something.
    pub fn family_act(&mut self, act: Act, label: &str) -> bool {
        let Some(id) = self.families.active else { return false };
        match act {
            Act::Select => self.family_escape(),
            Act::Properties => match self.families.active_doc_mut() {
                Some(doc) => {
                    doc.ribbon.properties = !doc.ribbon.properties;
                    true
                }
                None => false,
            },
            Act::Dialog(kind) => self.open_family_dialog(kind),
            Act::Manage(which) => {
                self.open_family_manage(which);
                true
            }
            Act::Save => self.save_family(id),
            Act::Favorites => self.add_family_to_favorites(id),
            Act::Load { close } => self.load_family(id, close),
            // The ribbon's selection delete leaves a connector or a nested instance alone; the browser's delete takes those.
            Act::Delete => self.family_delete() || self.family_browse_delete(),
            Act::Tool(tool) => self.family_tool(tool, label),
            Act::Never => false,
        }
    }

    /// A tool by its id: what the older row's button of the same key ran. Load Family needs the system's file dialog, which the window's
    /// handler asks (`ui/family/tools.rs`); a tool with no arm says so in the status bar.
    pub fn family_tool(&mut self, id: &'static str, label: &str) -> bool {
        if let Some(kind) = form_of(id) {
            return self.family_create_form(kind, false);
        }
        if let Some(kind) = id.strip_prefix("void-").and_then(form_of) {
            return self.family_create_form(kind, true);
        }
        if let Some((part, ..)) = create::PARTS.iter().find(|p| p.1 == id) {
            return self.family_add_symbol(*part);
        }
        if let Some((kind, ..)) = create::KINDS.iter().find(|k| k.1 == id) {
            return self.family_add_connector(*kind);
        }
        if let Some(tool) = modify::ALL.iter().find(|t| t.key() == id) {
            return self.family_modify_tool(*tool);
        }
        match id {
            "component" => self.family_component_tool(),
            "ref-plane" => self.family_datum_tool(false),
            "ref-line" => self.family_datum_tool(true),
            "measure" => self.family_measure_tool(),
            "dimension" => self.family_dimension_tool(DimKind::Aligned),
            "angular" => self.family_dimension_tool(DimKind::Angular),
            "radial" => self.family_dimension_tool(DimKind::Radial),
            "diameter" => self.family_dimension_tool(DimKind::Diameter),
            "align" => self.family_align_tool(),
            "pivot" => self.family_pivot_tool(),
            "remove-pivot" => {
                self.family_remove_pivot();
                true
            }
            "edit-form" => self.family_edit_selected_form(),
            "clip-copy" => self.family_copy(false),
            "clip-cut" => self.family_copy(true),
            "clip-paste" => self.family_pasted(None, Paste::Manual),
            "clip-same" => self.family_pasted(None, Paste::SamePlace),
            "clip-view" => self.family_pasted(None, Paste::CurrentView),
            "detail-coarse" | "detail-medium" | "detail-fine" => {
                let detail = match id {
                    "detail-coarse" => Detail::Coarse,
                    "detail-medium" => Detail::Medium,
                    _ => Detail::Fine,
                };
                self.family_detail(detail);
                true
            }
            "preview" => {
                self.family_preview_visibility();
                true
            }
            "hide-element" => self.family_temp(Asked::Hide { category: false }),
            "hide-category" => self.family_temp(Asked::Hide { category: true }),
            "isolate-element" => self.family_temp(Asked::Isolate { category: false }),
            "isolate-category" => self.family_temp(Asked::Isolate { category: true }),
            "temp-reset" => self.family_temp(Asked::Reset),
            "make-adaptive" => self.family_make_adaptive(false),
            "four-point" => self.family_make_adaptive(true),
            "load-family" => false,
            other => self.family_modelling_tool(other).unwrap_or_else(|| {
                self.message = Some(tf("{} is not in this window yet", &[t(label)]));
                false
            }),
        }
    }

    /// A button of an adaptive family's modelling view, by its id; none for an id that is not one of them.
    fn family_modelling_tool(&mut self, id: &str) -> Option<bool> {
        let tool = |app: &mut App, draw: Draw| {
            app.family_adaptive_tool(draw);
            true
        };
        Some(match id {
            "adaptive-modify" => tool(self, Draw::Modify),
            "adaptive-point" => tool(self, Draw::Point),
            "adaptive-line" => tool(self, Draw::Line(Vec::new())),
            "adaptive-move" => tool(self, Draw::Move { from: None, copy: false }),
            "adaptive-copy" => tool(self, Draw::Move { from: None, copy: true }),
            "adaptive-rotate" => self.family_adaptive_rotate(),
            "adaptive-delete" => self.family_adaptive_delete(),
            "adaptive-points" => self.family_adaptive_make(),
            "adaptive-solid" => self.family_adaptive_form(false),
            "adaptive-void" => self.family_adaptive_form(true),
            "adaptive-set" => {
                self.family_adaptive_pick_plane();
                true
            }
            "adaptive-show" => {
                self.family_adaptive_show_plane();
                true
            }
            "adaptive-replay" => self.family_replay_instance(),
            "adaptive-capture" => self.family_capture_placement(),
            "adaptive-apply" => self.family_apply_to_instance(),
            "adaptive-place" => self.family_place_instance(),
            "adaptive-reset" => self.family_reset_placement(),
            _ => return None,
        })
    }
}
