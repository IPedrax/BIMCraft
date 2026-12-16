//! Colorized tabs: the open projects' and families' tabs tinted with up to ten colours, assigned in the order the documents
//! were opened. The switch, the colours and which of them are on are the user's, kept in `settings.json` like the theme.

use egui::{Align, Id as UiId, Layout, RichText};

use crate::BimApp;
use crate::lang::t;
use crate::popup::Modal;
use crate::style::pal;

/// The most colours a set holds: one for each of the first ten open documents.
pub(crate) const MAX: usize = 10;

/// One colour of the set: on, or left out, and its sRGB value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Slot {
    pub on: bool,
    pub rgb: [u8; 3],
}

impl Default for Slot {
    fn default() -> Self {
        Self { on: true, rgb: [0, 0, 0] }
    }
}

/// Ten distinct colours that read on both the light and the dark interface.
const PALETTE: [[u8; 3]; MAX] = [
    [52, 120, 246],
    [34, 160, 107],
    [230, 126, 34],
    [142, 68, 173],
    [22, 160, 160],
    [192, 57, 43],
    [241, 196, 15],
    [216, 27, 96],
    [41, 128, 185],
    [124, 179, 66],
];

/// The user's colourized-tab settings.
#[derive(Clone, Debug, PartialEq)]
pub struct TabColors {
    /// Off until the user turns them on from the View tab's button.
    pub(crate) enabled: bool,
    pub(crate) slots: [Slot; MAX],
}

impl Default for TabColors {
    fn default() -> Self {
        let mut slots = [Slot::default(); MAX];
        for (slot, rgb) in slots.iter_mut().zip(PALETTE) {
            slot.rgb = rgb;
        }
        Self { enabled: false, slots }
    }
}

impl TabColors {
    /// The colours in force, in order: the slots that are on.
    pub(crate) fn active(&self) -> Vec<[u8; 3]> {
        if !self.enabled {
            return Vec::new();
        }
        self.slots.iter().filter(|s| s.on).map(|s| s.rgb).collect()
    }

    /// The colour of the document opened `rank`-th among the open ones; none past the last colour on.
    pub(crate) fn color_for(&self, rank: usize) -> Option<[u8; 3]> {
        self.active().get(rank).copied()
    }

    pub(crate) fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "enabled": self.enabled,
            "slots": self.slots.iter().map(|s| serde_json::json!({"on": s.on, "rgb": s.rgb})).collect::<Vec<_>>(),
        })
    }

    /// Reads back what is understood; anything missing or malformed keeps `base`'s.
    pub(crate) fn from_json(v: &serde_json::Value, base: TabColors) -> TabColors {
        let mut out = base;
        if let Some(enabled) = v["enabled"].as_bool() {
            out.enabled = enabled;
        }
        if let Some(slots) = v["slots"].as_array() {
            for (i, slot) in slots.iter().take(MAX).enumerate() {
                if let Some(on) = slot["on"].as_bool() {
                    out.slots[i].on = on;
                }
                if let Some(rgb) = read_rgb(&slot["rgb"]) {
                    out.slots[i].rgb = rgb;
                }
            }
        }
        out
    }
}

fn read_rgb(v: &serde_json::Value) -> Option<[u8; 3]> {
    let parts: Vec<u8> = v.as_array()?.iter().map(|c| c.as_u64().and_then(|c| u8::try_from(c).ok())).collect::<Option<_>>()?;
    parts.try_into().ok()
}

/// The Colorized Tabs dialog: a switch for the tinting and a row for each of the ten colours, each with its own switch.
pub(crate) fn window(app: &mut BimApp, ctx: &egui::Context) {
    if !app.tab_colors_open {
        return;
    }
    let mut colors = app.tab_colors.clone();
    let mut close = false;
    let r = Modal::new(UiId::new("colorized-tabs"), t("Colorized Tabs Properties")).width(390.0).show(ctx, |ui| {
        crate::popup::body(ui, |ui| {
            ui.checkbox(&mut colors.enabled, t("Colorized tabs"));
            ui.add_space(2.0);
            ui.label(RichText::new(t("Colors are assigned in order to the open projects and families, up to 10.")).color(pal().muted));
            ui.add_space(8.0);
            for (i, slot) in colors.slots.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    let mut on = slot.on;
                    if ui.checkbox(&mut on, format!("{} {}", t("Color"), i + 1)).changed() {
                        slot.on = on;
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let mut rgb = slot.rgb;
                        let swatch = crate::colour::srgb(ui, &mut rgb);
                        let swatch_label = format!("{} {} {}", t("Color"), i + 1, t("value"));
                        swatch.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::ColorButton, true, swatch_label.as_str()));
                        slot.rgb = rgb;
                        let (rect, _) = ui.allocate_exact_size(egui::vec2(56.0, 18.0), egui::Sense::hover());
                        let fill = if slot.on { egui::Color32::from_rgb(rgb[0], rgb[1], rgb[2]) } else { pal().muted.gamma_multiply(0.25) };
                        ui.painter().rect_filled(rect, 3.0, fill);
                        ui.painter().rect_stroke(rect, 3.0, egui::Stroke::new(1.0, pal().border), egui::StrokeKind::Inside);
                    });
                });
                ui.add_space(2.0);
            }
        });
        crate::popup::footer(ui, |ui| {
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                close = ui.button(t("Close")).clicked();
            });
        });
    });
    app.tab_colors = colors;
    if close || r.should_close() {
        app.tab_colors_open = false;
    }
}

/// The tab fill and ink of a tinted tab, mixed into the panel's own colour so the label stays readable in both themes.
pub(crate) fn tinted(tint: [u8; 3], active: bool, hovered: bool) -> (egui::Color32, egui::Stroke, egui::Color32) {
    let base = pal().panel;
    let t = egui::Color32::from_rgb(tint[0], tint[1], tint[2]);
    let share = if active {
        0.62
    } else if hovered {
        0.38
    } else {
        0.26
    };
    let mix = |a: egui::Color32, b: egui::Color32, s: f32| {
        let f = |x: u8, y: u8| (f32::from(x) * (1.0 - s) + f32::from(y) * s).round() as u8;
        egui::Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
    };
    let fill = mix(base, t, share);
    let stroke = if active { egui::Stroke::new(1.0, t) } else { egui::Stroke::NONE };
    (fill, stroke, pal().text)
}

/// Draws one tinted tab label, used by the window's tab bars.
pub(crate) fn tint_choice(tint: Option<[u8; 3]>, active: bool, hovered: bool) -> Option<(egui::Color32, egui::Stroke, egui::Color32)> {
    tint.map(|rgb| tinted(rgb, active, hovered))
}
