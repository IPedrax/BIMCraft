//! What a large icon is coloured in: three tones of the user's accent for what the tool is about, three greys with a little of
//! its hue for the rest, a grey for bare lines and a near-black outline. The 32 px masters are drawn in [`MASTER`]; a frame's
//! own colours take its place before a master is rasterized, so the icons follow the accent, the theme and the panels.

use egui::Color32;

use crate::style::{self, Palette};

/// The outline of every face, in every theme.
const OUTLINE: &str = "#1F2021";

/// An icon's colours: a face's by the way it faces, and those of a line drawn on the bare ribbon.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Colours {
    /// The faces, in [`MASTER`]'s order: the accent's top, front and shaded side, then the grey's.
    faces: [Color32; 6],
    /// Lines in those same six colours, stepped until they hold 3:1 on what a button sits on.
    lines: [Color32; 6],
    /// Bare line work with no accent.
    line: Color32,
    /// Lettering on a face in the accent.
    lettering: Color32,
}

/// The faces the masters are drawn in, names for the tones [`Colours::of`] puts in their place.
const MASTER: [&str; 6] = ["#62A5F5", "#3A88EE", "#2D70CB", "#8DA3C3", "#6D81A2", "#546782"];
const MASTER_LINE: &str = "#8C95A3";
const MASTER_LETTERING: &str = "#FFFFFF";

impl Colours {
    /// The colours for a theme, worked out in OKLCH: the accent's hue is kept, and its lightness held where three tones of it
    /// can be told apart and from the outline, however dark or pale the user's accent is.
    pub(super) fn of(p: &Palette) -> Self {
        let (l, c, h) = lch(p.accent);
        let l = l.clamp(0.56, 0.75);
        let tint = (c * 0.32).min(0.052);
        let faces = [
            rgb(l + 0.085, c * 0.85, h),
            rgb(l, c, h),
            rgb(l - 0.085, c * 0.92, h),
            rgb(0.71, tint, h),
            rgb(0.60, tint * 1.05, h),
            rgb(0.51, tint * 0.95, h),
        ];
        let grounds = [p.panel, p.bar, p.hover_fill, p.select_fill];
        let shown = |c| style::step(c, p.text, &grounds, 3.0);
        let lettering = if l > 0.7 { Color32::from_hex(OUTLINE).unwrap_or(Color32::BLACK) } else { Color32::WHITE };
        Self { faces, lines: faces.map(shown), line: shown(rgb(0.665, tint * 0.4, h)), lettering }
    }

    /// `master` in these colours.
    pub(super) fn dress(&self, master: &str) -> String {
        let hex = |c: Color32| format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b());
        // What is written is lowercase and the masters' own are uppercase, so no colour is replaced twice.
        let mut svg = master.replace(MASTER_LINE, &hex(self.line)).replace(MASTER_LETTERING, &hex(self.lettering));
        for ((of, face), line) in MASTER.iter().zip(self.faces).zip(self.lines) {
            svg = svg.replace(&format!("stroke=\"{of}\""), &format!("stroke=\"{}\"", hex(line))).replace(of, &hex(face));
        }
        svg
    }
}

fn linear(v: u8) -> f32 {
    let v = f32::from(v) / 255.0;
    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}

/// A colour's lightness, chroma and hue in OKLCH (Björn Ottosson's OKLab, public domain).
fn lch(c: Color32) -> (f32, f32, f32) {
    let (r, g, b) = (linear(c.r()), linear(c.g()), linear(c.b()));
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    let x = 1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s;
    let y = 0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s;
    (0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s, x.hypot(y), y.atan2(x))
}

/// The colour of a lightness, chroma and hue, its chroma lowered until a screen has it.
fn rgb(l: f32, chroma: f32, hue: f32) -> Color32 {
    let at = |chroma: f32| {
        let (x, y) = (chroma * hue.cos(), chroma * hue.sin());
        let long = (l + 0.396_337_78 * x + 0.215_803_76 * y).powi(3);
        let medium = (l - 0.105_561_346 * x - 0.063_854_17 * y).powi(3);
        let short = (l - 0.089_484_18 * x - 1.291_485_5 * y).powi(3);
        [
            4.076_741_7 * long - 3.307_711_6 * medium + 0.230_969_94 * short,
            -1.268_438 * long + 2.609_757_4 * medium - 0.341_319_4 * short,
            -0.004_196_086 * long - 0.703_418_6 * medium + 1.707_614_7 * short,
        ]
    };
    let shows = |c: &[f32; 3]| c.iter().all(|v| (-0.0005..=1.0005).contains(v));
    let found = (0..=40).map(|i| at(chroma * (1.0 - i as f32 / 40.0))).find(shows).unwrap_or_else(|| at(0.0));
    let [r, g, b] = found.map(|v| {
        let v = v.clamp(0.0, 1.0);
        let v = if v <= 0.003_130_8 { 12.92 * v } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
        (v * 255.0).round() as u8
    });
    Color32::from_rgb(r, g, b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::icons::Icon;
    use crate::style::{DARK, LIGHT, contrast};

    const ACCENTS: [u32; 9] = [0x81ACFF, 0x3A88EE, 0x000000, 0xFFFFFF, 0x842513, 0xFFB4A5, 0xE6C229, 0x00FF00, 0x808080];

    fn accented(p: Palette, accent: u32) -> Palette {
        let [_, r, g, b] = accent.to_be_bytes();
        Palette { accent: Color32::from_rgb(r, g, b), ..p }
    }

    #[test]
    fn the_masters_use_the_named_colours_and_no_other() {
        let known = [&MASTER[..], &[MASTER_LINE, MASTER_LETTERING, OUTLINE]].concat();
        for icon in Icon::ALL {
            for (at, _) in icon.svg(false).match_indices("=\"#") {
                let colour = icon.svg(false).get(at + 2..at + 9).unwrap_or_default();
                assert!(known.contains(&colour), "{icon:?} is drawn in {colour}");
            }
        }
    }

    #[test]
    fn a_themes_own_accent_is_the_colour_of_an_icons_front_face() {
        for p in [LIGHT, DARK] {
            let (front, accent) = (Colours::of(&p).faces[1], p.accent);
            let off = [(front.r(), accent.r()), (front.g(), accent.g()), (front.b(), accent.b())].map(|(a, b)| a.abs_diff(b));
            assert!(off.iter().all(|d| *d <= 1), "{front:?} for {accent:?}");
        }
    }

    #[test]
    fn whatever_the_accent_its_tones_step_down_and_lines_hold_3_to_1() {
        for theme in [LIGHT, DARK] {
            for accent in ACCENTS {
                let p = accented(theme, accent);
                let c = Colours::of(&p);
                let l = c.faces.map(|c| lch(c).0);
                assert!(l[0] > l[1] + 0.04 && l[1] > l[2] + 0.04, "{accent:06x}: {l:?}");
                assert!(l[3] > l[4] + 0.04 && l[4] > l[5] + 0.04, "{accent:06x}: {l:?}");
                for line in c.lines.into_iter().chain([c.line]) {
                    for ground in [p.panel, p.bar, p.hover_fill, p.select_fill] {
                        assert!(contrast(line, ground) >= 3.0, "{accent:06x}: {line:?} on {ground:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn dressing_a_master_leaves_none_of_its_own_colours() {
        let c = Colours::of(&accented(LIGHT, 0xE8862E));
        for icon in Icon::ALL {
            let svg = c.dress(icon.svg(false));
            assert!(MASTER.iter().chain([&MASTER_LINE, &MASTER_LETTERING]).all(|m| !svg.contains(m)), "{icon:?}");
        }
    }
}
