//! The formatting controls of a text type, drawn once from the core's [`TEXT_TYPE_FIELDS`]: Text Type Properties and
//! the Properties palette's viewport title formatting both use this walk, so a setting added to `TextType` appears in
//! both places.

use bimcraft_core::dims::Background;
use bimcraft_core::spots::Arrowhead;
use bimcraft_core::text::{TEXT_TYPE_FIELDS, TextType, TextTypeField, TextTypeFieldKind};
use bimcraft_core::units::Units;
use bimcraft_i18n::msg;
use egui::{ComboBox, DragValue, TextEdit, Ui};

use crate::lang::{t, tf};
use crate::typeprops;

/// Where a formatting field is drawn: the Type Properties table, or a row of the Properties palette's grid.
pub(crate) trait FormatSink {
    fn group(&mut self, name: &str);
    fn color(&mut self, label: &str, rgb: &mut [u8; 3]);
    fn pen(&mut self, label: &str, pen: &mut u8);
    fn check(&mut self, label: &str, on: &mut bool);
    fn number(&mut self, field: &TextTypeField, value: &mut f64, units: Units);
    fn font(&mut self, label: &str, font: &mut String, fonts: &[String], find: &mut String);
    fn background(&mut self, label: &str, background: &mut Background);
    fn arrowhead(&mut self, label: &str, head: &mut Arrowhead);
    /// Whether what it formats can have a leader: a viewport's title hasn't, so its rows say nothing of one.
    fn leaders(&self) -> bool {
        true
    }
}

/// Field `d` of a size on paper, mm, shown and typed as a project in `units` says one: 3/32", or 2.5 mm.
pub(crate) fn on_paper(d: DragValue<'_>, units: Units) -> DragValue<'_> {
    d.custom_formatter(move |mm, _| units.paper(mm)).custom_parser(move |s| units.parse_paper(s))
}

/// Every formatting control of a [`TextType`], in the order [`TEXT_TYPE_FIELDS`] gives them. `label`s are the English
/// msgids of the core's descriptor; each sink shows them through `t`.
/// Sizes are in inches in a project of `units` in feet or inches, else in millimetres.
pub(crate) fn text_format_controls<S: FormatSink + ?Sized>(
    sink: &mut S,
    tt: &mut TextType,
    fonts: &[String],
    find: &mut String,
    units: Units,
) {
    let mut group = "";
    for field in TEXT_TYPE_FIELDS {
        if field.group != group {
            sink.group(field.group);
            group = field.group;
        }
        match field.kind {
            TextTypeFieldKind::LeaderArrowhead | TextTypeFieldKind::ArrowheadSize if !sink.leaders() => {}
            TextTypeFieldKind::LeaderArrowhead => sink.arrowhead(field.label, &mut tt.leader_arrowhead),
            TextTypeFieldKind::ArrowheadSize if tt.leader_arrowhead == Arrowhead::None => {}
            TextTypeFieldKind::ArrowheadSize => sink.number(field, &mut tt.arrowhead_size, units),
            TextTypeFieldKind::Color => sink.color(field.label, &mut tt.color),
            TextTypeFieldKind::BorderPen => sink.pen(field.label, &mut tt.border_pen.0),
            TextTypeFieldKind::Background => sink.background(field.label, &mut tt.background),
            TextTypeFieldKind::Border => sink.check(field.label, &mut tt.border),
            TextTypeFieldKind::BorderOffset => sink.number(field, &mut tt.border_offset, units),
            TextTypeFieldKind::Font => sink.font(field.label, &mut tt.font, fonts, find),
            TextTypeFieldKind::Size => sink.number(field, &mut tt.size, units),
            TextTypeFieldKind::Bold => sink.check(field.label, &mut tt.bold),
            TextTypeFieldKind::Italic => sink.check(field.label, &mut tt.italic),
            TextTypeFieldKind::Underline => sink.check(field.label, &mut tt.underline),
            TextTypeFieldKind::AllCaps => sink.check(field.label, &mut tt.all_caps),
            TextTypeFieldKind::WidthFactor => sink.number(field, &mut tt.width_factor, units),
            TextTypeFieldKind::LetterSpacing => sink.number(field, &mut tt.letter_spacing, units),
            // A title is one line.
            TextTypeFieldKind::LineSpacing | TextTypeFieldKind::ParagraphSpacing if !sink.leaders() => {}
            TextTypeFieldKind::LineSpacing => sink.number(field, &mut tt.line_spacing, units),
            TextTypeFieldKind::ParagraphSpacing => sink.number(field, &mut tt.paragraph_spacing, units),
        }
    }
}

/// The `text_type` command for a type as typed, under `name`: `like` names the type it was copied from when that is
/// another (a new name or duplicate); every formatting field is given explicitly from `t`.
pub(crate) fn type_params(name: &str, like: Option<&str>, t: &TextType) -> serde_json::Value {
    let mut p = serde_json::json!({
        "name": name, "font": t.font, "size": t.size, "bold": t.bold, "italic": t.italic, "underline": t.underline, "all_caps": t.all_caps,
        "width_factor": t.width_factor, "letter_spacing": t.letter_spacing, "line_spacing": t.line_spacing,
        "paragraph_spacing": t.paragraph_spacing, "color": t.color, "border": t.border, "border_offset": t.border_offset,
        "border_pen": t.border_pen.0, "background": t.background, "leader_arrowhead": t.leader_arrowhead, "arrowhead_size": t.arrowhead_size
    });
    if let Some(like) = like {
        p["like"] = serde_json::json!(like);
    }
    p
}

/// The font drop-down with its search field: the one widget both the dialog and the palette use.
pub(crate) fn font_combo(ui: &mut Ui, salt: &str, font: &mut String, fonts: &[String], find: &mut String, labelled_by: egui::Id) {
    ComboBox::from_id_salt(salt)
        .selected_text(font.as_str())
        .width(ui.available_width())
        .height(320.0)
        .show_ui(ui, |ui| {
            ui.add(TextEdit::singleline(find).hint_text(t("Search fonts")).desired_width(180.0));
            let needle = find.trim().to_lowercase();
            for f in fonts.iter().filter(|f| f.to_lowercase().contains(&needle)) {
                ui.selectable_value(font, f.clone(), f);
            }
        })
        .response
        .labelled_by(labelled_by);
}

impl FormatSink for typeprops::Table<'_> {
    fn group(&mut self, name: &str) {
        self.group(name);
    }

    fn color(&mut self, label: &str, rgb: &mut [u8; 3]) {
        self.color(t(label), rgb);
    }

    fn pen(&mut self, label: &str, pen: &mut u8) {
        self.drag(t(label), DragValue::new(pen).range(0..=bimcraft_core::pen::MAX_PEN));
    }

    fn check(&mut self, label: &str, on: &mut bool) {
        self.check(t(label), on);
    }

    fn number(&mut self, field: &TextTypeField, value: &mut f64, units: Units) {
        let mut d = DragValue::new(value).range(field.min..=field.max).speed(field.speed).max_decimals(field.decimals as usize);
        if field.mm {
            d = on_paper(d, units);
        }
        self.drag(t(field.label), d);
    }

    fn background(&mut self, label: &str, background: &mut Background) {
        crate::spots::choice(
            self,
            t(label),
            background,
            &[(Background::Transparent, msg!("Transparent")), (Background::Opaque, msg!("Opaque"))],
        );
    }

    fn arrowhead(&mut self, label: &str, head: &mut Arrowhead) {
        crate::spots::choice(self, t(label), head, &crate::spots::ARROWHEADS);
    }

    fn font(&mut self, label: &str, font: &mut String, fonts: &[String], find: &mut String) {
        self.row(t(label), |ui, l| font_combo(ui, "text-type-font", font, fonts, find, l));
        // What letters it on this system, where that is another font.
        let drawn = bimcraft_core::text::resolve(font, false, false);
        if !drawn.family().eq_ignore_ascii_case(font.trim()) {
            self.shown("", &tf("Not on this system: drawn with {}", &[drawn.family()]));
        }
    }
}
