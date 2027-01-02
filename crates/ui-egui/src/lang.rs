//! The interface's language: English, as the code writes it, Brazilian Portuguese, Spanish, Polish, Czech, French, German, Dutch,
//! Italian, Vietnamese, Russian, Turkish, Simplified or Traditional Chinese, or Ukrainian. What
//! the window shows goes through [`t`], English being its own key; the widget helpers translate
//! their labels and tips, so most call sites pass English and read it back translated. What a
//! project holds (names, what its drawings say) follows the project's language instead, and the
//! core's messages, which agents read too, stay English.
//!
//! Chinese is the window's alone ([`Lang`]): a drawing's lettering is drawn in code and has no hanzi, so a project is never
//! in it. Chinese interface translations, including schedule headings, live in `translations/ui/zh.po`, one entry for each of
//! the interface's messages: an entry it lacks shows in English. The window draws hanzi with a system font (`font.rs`).
//!
//! Turkish is the window's alone, as Chinese is: its catalog is `translations/ui/tr.po`, and new projects are named in English.
//!
//! Vietnamese is a project's language too: the window's catalog is `translations/ui/vi.po`, the drawings'
//! `translations/project/vi.po`, and the window's own fonts and a drawing's lettering both have its letters.
//!
//! Ukrainian is a project's language too: the window's catalog is `translations/ui/uk.po`, the drawings'
//! `translations/project/uk.po`, and IBM Plex Sans and the stroke lettering both have its letters.

use bimcraft_i18n::msg;

mod font;
#[cfg(test)]
pub(crate) use font::no_fonts;
pub use font::{Fonts, Script};
include!(concat!(env!("OUT_DIR"), "/catalogs.rs"));

// English keys retained for compatibility with text selected indirectly or stored by older versions.
const _: &[&str] = &[
    msg!("Backups kept"),
    msg!("start"),
    msg!("end"),
    msg!("Click which way it climbs: its risers take it up to the level above. Esc cancels."),
    msg!("Open a schedule"),
    msg!("Stair: click where it starts, then which way it climbs"),
    msg!("Dimension"),
    msg!("Dimensions"),
    msg!("Tag"),
    msg!("Windows"),
];

use std::cell::Cell;

use bimcraft_core::language::Language;
use egui::epaint::text::{FontInsert, FontPriority, InsertFontFamily};
use egui::{Context, FontData, Id};

/// The interface's language: one of a project's languages, or Turkish, or Simplified or Traditional Chinese.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Lang {
    #[default]
    English,
    Portuguese,
    Spanish,
    Polish,
    Czech,
    French,
    German,
    Dutch,
    Italian,
    Vietnamese,
    Russian,
    Turkish,
    Chinese,
    TraditionalChinese,
    Ukrainian,
}

impl Lang {
    pub const ALL: [Lang; 15] = [
        Lang::English,
        Lang::Portuguese,
        Lang::Spanish,
        Lang::Polish,
        Lang::Czech,
        Lang::French,
        Lang::German,
        Lang::Dutch,
        Lang::Italian,
        Lang::Vietnamese,
        Lang::Russian,
        Lang::Turkish,
        Lang::Chinese,
        Lang::TraditionalChinese,
        Lang::Ukrainian,
    ];

    /// Whether it is drawn in hanzi, which the window's own fonts have none of.
    pub fn is_chinese(self) -> bool {
        matches!(self, Lang::Chinese | Lang::TraditionalChinese)
    }

    /// The project catalog this interface language maps to, or `None` when the language is interface-only (Turkish and Chinese have no
    /// project catalog yet, so drawings stay in English).
    pub fn project_catalog(self) -> Option<Language> {
        match self {
            Lang::Turkish | Lang::Chinese | Lang::TraditionalChinese => None,
            Lang::English => Some(Language::English),
            Lang::Portuguese => Some(Language::Portuguese),
            Lang::Spanish => Some(Language::Spanish),
            Lang::Polish => Some(Language::Polish),
            Lang::Czech => Some(Language::Czech),
            Lang::French => Some(Language::French),
            Lang::German => Some(Language::German),
            Lang::Dutch => Some(Language::Dutch),
            Lang::Italian => Some(Language::Italian),
            Lang::Vietnamese => Some(Language::Vietnamese),
            Lang::Russian => Some(Language::Russian),
            Lang::Ukrainian => Some(Language::Ukrainian),
        }
    }

    /// The project language that goes with it, which new projects are named in: Turkish and Chinese, either kind, have none, so English.
    pub fn project(self) -> Language {
        self.project_catalog().unwrap_or(Language::English)
    }

    /// Its code in the settings file: en, pt, es, pl, vi, ru, tr, zh, zh_TW (also the name of its catalog).
    pub fn code(self) -> &'static str {
        match self {
            Lang::Turkish => "tr",
            Lang::Chinese => "zh",
            Lang::TraditionalChinese => "zh_TW",
            other => other.project().code(),
        }
    }

    /// Its name, in itself: Chinese in hanzi only once the window is drawn in it, which is when it can draw them.
    pub fn label(self) -> &'static str {
        match self {
            Lang::Turkish => "Türkçe",
            Lang::Chinese if get() == Lang::Chinese => "简体中文",
            Lang::Chinese => "Chinese (Simplified)",
            Lang::TraditionalChinese if get() == Lang::TraditionalChinese => "繁體中文",
            Lang::TraditionalChinese => "Chinese (Traditional)",
            other => other.project().label(),
        }
    }

    /// A language by its code or name, or from a locale as systems give one: pt-BR, es_419.UTF-8, tr-TR, vi-VN, zh-CN, zh-TW. The
    /// Traditional locales (zh-TW, zh-HK, zh-MO, zh-Hant) are Traditional Chinese, the others Simplified.
    pub fn from_code(code: &str) -> Option<Lang> {
        let lower = code.trim().to_lowercase();
        let parts: Vec<&str> = lower.split(['-', '_', '.', '@']).collect();
        if matches!(parts[0], "vi" | "vietnamese") || lower == "tiếng việt" {
            return Some(Lang::Vietnamese);
        }
        if matches!(parts[0], "tr" | "turkish") || matches!(lower.as_str(), "türkçe" | "turkce") {
            return Some(Lang::Turkish);
        }
        if matches!(parts[0], "zh" | "chinese") || matches!(lower.as_str(), "简体中文" | "繁體中文") {
            let traditional = lower == "繁體中文" || parts.iter().any(|p| matches!(*p, "tw" | "hk" | "mo" | "hant"));
            return Some(if traditional { Lang::TraditionalChinese } else { Lang::Chinese });
        }
        Language::from_code(code).map(Lang::from)
    }
}

impl From<Language> for Lang {
    fn from(language: Language) -> Lang {
        match language {
            Language::English | Language::Swedish => Lang::English,
            Language::Portuguese => Lang::Portuguese,
            Language::Spanish => Lang::Spanish,
            Language::Polish => Lang::Polish,
            Language::Czech => Lang::Czech,
            Language::French => Lang::French,
            Language::German => Lang::German,
            Language::Dutch => Lang::Dutch,
            Language::Italian => Lang::Italian,
            Language::Vietnamese => Lang::Vietnamese,
            Language::Russian => Lang::Russian,
            Language::Ukrainian => Lang::Ukrainian,
        }
    }
}

thread_local! {
    /// The language this frame is drawn in: each window draws on its own thread.
    static LANG: Cell<Lang> = const { Cell::new(Lang::English) };
}

pub fn set(language: Lang) {
    LANG.with(|l| l.set(language));
}

pub fn get() -> Lang {
    LANG.with(Cell::get)
}

/// The language the system's settings ask for (on Linux, `LC_ALL`, `LC_MESSAGES` or `LANG`), when
/// it's one there is; else English.
pub fn from_env() -> Lang {
    sys_locale::get_locale().and_then(|l| Lang::from_code(&l)).unwrap_or_default()
}

/// Said when the window cannot be put in Chinese.
pub const NO_CHINESE_FONT: &str =
    msg!("No font with Chinese characters was found on this system: install one (such as Noto Sans CJK) and choose Chinese again.");

/// Whether `ctx` has had the CJK fonts put behind its own: [`use_cjk_font`] has looked once, and whether a font with the hanzi
/// was among them.
fn cjk_font_tried(ctx: &Context) -> Option<bool> {
    ctx.data(|d| d.get_temp::<Option<bool>>(Id::unique("cjk-font"))).flatten()
}

/// Looks for fonts with the hanzi and the Hangul. The app holds one, so that a test can say there is none.
pub type FontFinder = fn() -> Fonts;

/// The fonts of the system's [`use_cjk_font`] looks for.
pub fn cjk_fonts() -> Fonts {
    font::find()
}

/// Puts the fonts that `find` finds, with the hanzi and the Hangul, behind the window's own, once, whatever language the window
/// speaks: content — a floor's name from a Korean file, a note on a sheet — is not the interface's. True when a font with the
/// hanzi was among them, for the Chinese choice to warn without one.
pub fn use_cjk_font(ctx: &Context, find: FontFinder) -> bool {
    if let Some(hanzi) = cjk_font_tried(ctx) {
        return hanzi;
    }
    let fonts = find();
    for (bytes, index, script) in fonts.fonts {
        let mut data = FontData::from_owned(bytes);
        data.index = index;
        let name = match script {
            Script::Han => "cjk-han",
            Script::Hangul => "cjk-hangul",
            Script::Both => "cjk",
        };
        let families = crate::style::families().map(|family| InsertFontFamily { family, priority: FontPriority::Lowest });
        ctx.add_font(FontInsert::new(name, data, families.into()));
    }
    ctx.data_mut(|d| d.insert_temp(Id::unique("cjk-font"), Some(fonts.hanzi)));
    fonts.hanzi
}

/// Tests have no say in which fonts a machine has: a window is told it has one.
#[cfg(test)]
pub(crate) fn assume_cjk_font(ctx: &Context) {
    ctx.data_mut(|d| d.insert_temp(Id::unique("cjk-font"), Some(true)));
}

/// `english` in the interface's language.
pub fn t(english: &str) -> &str {
    crate::keys::kept(translated_in(get(), english).unwrap_or(english))
}

/// `english` in `lang`, when a non-English interface catalog has a finished translation.
pub fn translated_in(lang: Lang, english: &str) -> Option<&'static str> {
    match lang {
        Lang::Vietnamese | Lang::Turkish | Lang::Chinese | Lang::TraditionalChinese => {
            bimcraft_i18n::translated(CATALOGS, lang.code(), "", english)
        }
        other => translated(other.project(), english),
    }
}

/// An interface translation for one of the project languages, when the catalog has it.
pub fn translated(language: Language, english: &str) -> Option<&'static str> {
    if language == Language::English {
        return None;
    }
    bimcraft_i18n::translated(CATALOGS, language.code(), "", english)
}

/// A message whose meaning is distinguished by a PO `msgctxt`.
pub fn tc<'a>(context: &str, english: &'a str) -> &'a str {
    bimcraft_i18n::translated(CATALOGS, get().code(), context, english).unwrap_or(english)
}

/// `template` translated, its `{}`s filled with `args` in order.
pub fn tf(template: &str, args: &[&str]) -> String {
    args.iter().fold(t(template).to_string(), |s, a| s.replacen("{}", a, 1))
}

/// A key that sorts a name the way a reader reads it: lower case, with the Latin diacritics of the
/// languages the window speaks folded onto their letters. `Ściany` sorts as `sciany`, `Ống` as `ong`.
pub fn sort_key(name: &str) -> String {
    name.chars().flat_map(char::to_lowercase).filter(|c| *c != '\u{307}').map(fold_latin).collect()
}

/// `text` in lower case, as a search compares it. Rust lowercases `İ` to `i` and a combining dot and leaves `ı` apart from `i`,
/// so a Turkish name would match neither `izmir` nor `ısı`; both fold onto `i`.
pub fn fold_case(text: &str) -> String {
    text.chars().flat_map(char::to_lowercase).filter(|c| *c != '\u{307}').map(|c| if c == 'ı' { 'i' } else { c }).collect()
}

fn fold_latin(c: char) -> char {
    match c {
        // a
        'á' | 'à' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' => 'a',
        // c
        'ç' | 'ć' | 'č' => 'c',
        // d
        'ď' | 'đ' => 'd',
        // e
        'é' | 'è' | 'ê' | 'ë' | 'ē' | 'ė' | 'ę' | 'ě' => 'e',
        // g
        'ğ' => 'g',
        // i
        'í' | 'ì' | 'î' | 'ï' | 'ī' | 'į' | 'ı' => 'i',
        // l
        'ł' => 'l',
        // n
        'ñ' | 'ń' | 'ň' => 'n',
        // o
        'ó' | 'ò' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ő' | 'ơ' => 'o',
        // r
        'ř' => 'r',
        // s
        'ś' | 'š' | 'ş' | 'ș' => 's',
        // t
        'ť' | 'ț' | 'ţ' => 't',
        // u
        'ú' | 'ù' | 'û' | 'ü' | 'ū' | 'ů' | 'ű' | 'ų' | 'ư' => 'u',
        // y
        'ý' | 'ÿ' => 'y',
        // z
        'ź' | 'ż' | 'ž' => 'z',
        // Vietnamese tone-marked vowels, precomposed
        'ạ' | 'ả' | 'ấ' | 'ầ' | 'ẩ' | 'ẫ' | 'ậ' | 'ắ' | 'ằ' | 'ẳ' | 'ẵ' | 'ặ' => 'a',
        'ẹ' | 'ẻ' | 'ẽ' | 'ế' | 'ề' | 'ể' | 'ễ' | 'ệ' => 'e',
        'ỉ' | 'ị' => 'i',
        'ọ' | 'ỏ' | 'ố' | 'ồ' | 'ổ' | 'ỗ' | 'ộ' | 'ớ' | 'ờ' | 'ở' | 'ỡ' | 'ợ' => 'o',
        'ụ' | 'ủ' | 'ứ' | 'ừ' | 'ử' | 'ữ' | 'ự' => 'u',
        'ỳ' | 'ỵ' | 'ỷ' | 'ỹ' => 'y',
        other => other,
    }
}

/// Element `id`'s category name in the interface: table annotations keep their own kinds' names (`Graphic Schedule`, `Legend`,
/// `Note Block`) rather than the shared `table` category's.
pub fn element_category(model: &bimcraft_core::model::Model, id: bimcraft_core::model::Id, several: bool) -> String {
    match model.elements.get(id) {
        Some(bimcraft_core::model::Element::Table(table)) if table.kind == bimcraft_core::table::TableKind::GraphicSchedule => {
            return t(if several { "Graphic Schedules" } else { "Graphic Schedule" }).to_string();
        }
        _ => {}
    }
    category(model.elements.get(id).map_or("element", |e| bimcraft_core::graphics::named_category(model, e)), several)
}

/// An element category's name, of one (`Wall`) or of several (`Walls`).
pub fn category(category: &str, several: bool) -> String {
    let (one, many) = match category {
        "wall" => (msg!("category", "Wall"), msg!("category-plural", "Walls")),
        "view" => (msg!("category", "View"), msg!("category-plural", "Views")),
        "materiallayer" => (msg!("category", "Material Layer"), msg!("category-plural", "Material Takeoff")),
        "annotation" => (msg!("category", "Generic Annotation"), msg!("category-plural", "Generic Annotations")),
        "keynote" => (msg!("category", "Keynote"), msg!("category-plural", "Keynotes")),
        "wallsweep" => return t(if several { "Wall Sweeps" } else { "Wall Sweep" }).to_string(),
        "door" => (msg!("category", "Door"), msg!("category-plural", "Doors")),
        "window" => (msg!("category", "Window"), msg!("category-plural", "Windows")),
        "floor" => (msg!("category", "Floor"), msg!("category-plural", "Floors")),
        "room" => (msg!("category", "Room"), msg!("category-plural", "Rooms")),
        "level" => (msg!("category", "Level"), msg!("category-plural", "Levels")),
        "grid" => (msg!("category", "Grid"), msg!("category-plural", "Grids")),
        "dimension" => (msg!("category", "Dimension"), msg!("category-plural", "Dimensions")),
        "tag" => (msg!("category", "Tag"), msg!("category-plural", "Tags")),
        "section" => (msg!("category", "Section"), msg!("category-plural", "Sections")),
        "drafting" => (msg!("category", "Drafting View"), msg!("category-plural", "Drafting Views")),
        "elevation" => (msg!("category", "Elevation"), msg!("category-plural", "Elevations")),
        "camera" => (msg!("category", "Camera"), msg!("category-plural", "Cameras")),
        "sheet" => (msg!("category", "Sheet"), msg!("category-plural", "Sheets")),
        "titleblock" => (msg!("category", "Title Block"), msg!("category-plural", "Title Blocks")),
        "viewport" => (msg!("category", "Viewport"), msg!("category-plural", "Viewports")),
        "column" => (msg!("category", "Column"), msg!("category-plural", "Columns")),
        "fascia" => (msg!("category", "Fascia"), msg!("category-plural", "Fascias")),
        "dormercut" => (msg!("category", "Dormer Cut"), msg!("category-plural", "Dormer Cuts")),
        "truss" => (msg!("category", "Truss"), msg!("category-plural", "Trusses")),
        "downspout" => (msg!("category", "Downspout"), msg!("category-plural", "Downspouts")),
        "connection" => (msg!("category", "Connection"), msg!("category-plural", "Connections")),
        "gutter" => (msg!("category", "Gutter"), msg!("category-plural", "Gutters")),
        "component" => (msg!("category", "Component"), msg!("category-plural", "Components")),
        "furniture" => (msg!("category", "Furniture"), msg!("category-plural", "Furniture")),
        "casework" => (msg!("category", "Casework"), msg!("category-plural", "Casework")),
        "plumbing" => (msg!("category", "Plumbing Fixture"), msg!("category-plural", "Plumbing Fixtures")),
        "drain" => (msg!("category", "Drain"), msg!("category-plural", "Drains")),
        "pipefitting" => (msg!("category", "Pipe Fitting"), msg!("category-plural", "Pipe Fittings")),
        "pipeaccessory" => (msg!("category", "Pipe Accessory"), msg!("category-plural", "Pipe Accessories")),
        "ductfitting" => (msg!("category", "Duct Fitting"), msg!("category-plural", "Duct Fittings")),
        "ductaccessory" => (msg!("category", "Duct Accessory"), msg!("category-plural", "Duct Accessories")),
        "cabletrayfitting" => (msg!("category", "Cable Tray Fitting"), msg!("category-plural", "Cable Tray Fittings")),
        "conduitfitting" => (msg!("category", "Conduit Fitting"), msg!("category-plural", "Conduit Fittings")),
        "equipment" => (msg!("category", "Electrical Equipment"), msg!("category-plural", "Electrical Equipment")),
        "outlet" => (msg!("category", "Outlet"), msg!("category-plural", "Outlets")),
        "switch" => (msg!("category", "Switch"), msg!("category-plural", "Switches")),
        "airterminal" => (msg!("category", "Air Terminal"), msg!("category-plural", "Air Terminals")),
        "earthing" => (msg!("category", "Earthing Electrode"), msg!("category-plural", "Earthing Electrodes")),
        "inspectionbox" => (msg!("category", "Inspection Box"), msg!("category-plural", "Inspection Boxes")),
        "lighting" => (msg!("category", "Lighting Fixture"), msg!("category-plural", "Lighting Fixtures")),
        "generic" => (msg!("category", "Generic Component"), msg!("category-plural", "Generic Components")),
        "dataoutlet" => (msg!("category", "Data Outlet"), msg!("category-plural", "Data Outlets")),
        "voiceoutlet" => (msg!("category", "Voice Outlet"), msg!("category-plural", "Voice Outlets")),
        "patchpanel" => (msg!("category", "Patch Panel"), msg!("category-plural", "Patch Panels")),
        "rack" => (msg!("category", "Rack"), msg!("category-plural", "Racks")),
        "mechanical" => (msg!("category", "Mechanical Equipment"), msg!("category-plural", "Mechanical Equipment")),
        "specialty" => (msg!("category", "Specialty Equipment"), msg!("category-plural", "Specialty Equipment")),
        "audiovisual" => (msg!("category", "Audio Visual Device"), msg!("category-plural", "Audio Visual Devices")),
        "fireprotection" => (msg!("category", "Fire Protection"), msg!("category-plural", "Fire Protection")),
        "firealarm" => (msg!("category", "Fire Alarm Device"), msg!("category-plural", "Fire Alarm Devices")),
        "entourage" => (msg!("category", "Entourage"), msg!("category-plural", "Entourage")),
        "planting" => (msg!("category", "Plant"), msg!("category-plural", "Planting")),
        "site" => (msg!("category", "Site"), msg!("category-plural", "Site")),
        "stair" => (msg!("category", "Stair"), msg!("category-plural", "Stairs")),
        "roof" => (msg!("category", "Roof"), msg!("category-plural", "Roofs")),
        "ceiling" => (msg!("category", "Ceiling"), msg!("category-plural", "Ceilings")),
        "soffit" => (msg!("category", "Roof Soffit"), msg!("category-plural", "Roof Soffits")),
        "shaft" => (msg!("category", "Shaft Opening"), msg!("category-plural", "Shaft Openings")),
        "mass" => (msg!("category", "Mass"), msg!("category-plural", "Masses")),
        "material" => (msg!("category", "Material"), msg!("category-plural", "Materials")),
        "part" => (msg!("category", "Building Part"), msg!("category-plural", "Building Parts")),
        "toposolid" => (msg!("category", "Toposolid"), msg!("category-plural", "Toposolids")),
        "toposurface" => (msg!("category", "Toposurface"), msg!("category-plural", "Toposurfaces")),
        "region" => (msg!("category", "Filled Region"), msg!("category-plural", "Filled Regions")),
        "stairstorey" => (msg!("category", "Stair Storey"), msg!("category-plural", "Stair Storeys")),
        "massfloor" => (msg!("category", "Mass Floor"), msg!("category-plural", "Mass Floors")),
        // A type category, not an element's: its types under Families, Type Properties' system family.
        "framing" => (msg!("category", "Framing"), msg!("category-plural", "Framing Types")),
        "framingsystem" => (msg!("category", "Framing System"), msg!("category-plural", "Framing Systems")),
        "framingmember" => (msg!("category", "Framing Member"), msg!("category-plural", "Framing Members")),
        "structuralframing" => (msg!("category", "Structural Framing"), msg!("category-plural", "Structural Framing")),
        "ramp" => (msg!("category", "Ramp"), msg!("category-plural", "Ramps")),
        "railing" => (msg!("category", "Railing"), msg!("category-plural", "Railings")),
        "railingrail" => (msg!("category", "Railing Rail"), msg!("category-plural", "Railing Rails")),
        "railingpost" => (msg!("category", "Railing Post"), msg!("category-plural", "Railing Posts")),
        "railingbaluster" => (msg!("category", "Railing Baluster"), msg!("category-plural", "Railing Balusters")),
        "railingpanel" => (msg!("category", "Railing Panel"), msg!("category-plural", "Railing Panels")),
        "creeper" => (msg!("category", "Creeper"), msg!("category-plural", "Creepers")),
        "propertyline" => (msg!("category", "Property Line"), msg!("category-plural", "Property Lines")),
        "curtainpanel" => (msg!("category", "Curtain Panel"), msg!("category-plural", "Curtain Panels")),
        "mullion" => (msg!("category", "Mullion"), msg!("category-plural", "Mullions")),
        "cornermullion" => (msg!("category", "Corner Mullion"), msg!("category-plural", "Corner Mullions")),
        "roomseparator" => (msg!("category", "Room Separator"), msg!("category-plural", "Room Separators")),
        "area" => (msg!("category", "Area"), msg!("category-plural", "Areas")),
        "arealine" => (msg!("category", "Area Line"), msg!("category-plural", "Area Lines")),
        "beam" => (msg!("category", "Beam"), msg!("category-plural", "Beams")),
        "structuralcolumn" => (msg!("category", "Structural Column"), msg!("category-plural", "Structural Columns")),
        "rebar" => (msg!("category", "Rebar"), msg!("category-plural", "Rebar")),
        "footing" => (msg!("category", "Footing"), msg!("category-plural", "Footings")),
        "stripfooting" => (msg!("category", "Strip Footing"), msg!("category-plural", "Strip Footings")),
        "pipe" => (msg!("category", "Pipe"), msg!("category-plural", "Pipes")),
        "irrigationpipe" => (msg!("category", "Irrigation Pipe"), msg!("category-plural", "Irrigation Pipes")),
        "irrigationsprinkler" => (msg!("category", "Irrigation Sprinkler"), msg!("category-plural", "Irrigation Sprinklers")),
        "irrigationvalve" => (msg!("category", "Irrigation Valve"), msg!("category-plural", "Irrigation Valves")),
        // A schedule's category alone: a row for each zone.
        "irrigationzone" => (msg!("category", "Irrigation Zone"), msg!("category-plural", "Irrigation Zones")),
        "hanger" => (msg!("category", "Hanger"), msg!("category-plural", "Hangers")),
        "duct" => (msg!("category", "Duct"), msg!("category-plural", "Ducts")),
        "conduit" => (msg!("category", "Conduit"), msg!("category-plural", "Conduits")),
        "cabletray" => (msg!("category", "Cable Tray"), msg!("category-plural", "Cable Trays")),
        "wire" => (msg!("category", "Wire"), msg!("category-plural", "Wires")),
        "cable" => (msg!("category", "Cable"), msg!("category-plural", "Cables")),
        "curb" => (msg!("category", "Curb"), msg!("category-plural", "Curbs")),
        "hardscape" => (msg!("category", "Hardscape"), msg!("category-plural", "Hardscape")),
        "downconductor" => (msg!("category", "Down Conductor"), msg!("category-plural", "Down Conductors")),
        "groundconductor" => (msg!("category", "Earthing Conductor"), msg!("category-plural", "Earthing Conductors")),
        "text" => (msg!("category", "Text Note"), msg!("category-plural", "Text Notes")),
        "table" => (msg!("category", "TextTable"), msg!("category-plural", "TextTables")),
        "graphiclegend" => (msg!("category", "Type Elevation"), msg!("category-plural", "Type Elevations")),
        "line" => (msg!("category", "Detail Line"), msg!("category-plural", "Lines")),
        "revision" => (msg!("category", "Revision"), msg!("category-plural", "Revisions")),
        "revisioncloud" => (msg!("category", "Revision Cloud"), msg!("category-plural", "Revision Clouds")),
        "spot" => (msg!("category", "Spot Elevation"), msg!("category-plural", "Spot Elevations")),
        "spotcoordinate" => (msg!("category", "Spot Coordinate"), msg!("category-plural", "Spot Coordinates")),
        "detailitem" => (msg!("category", "Detail Item"), msg!("category-plural", "Detail Items")),
        "northarrow" => (msg!("category", "North Arrow"), msg!("category-plural", "North Arrows")),
        "scopebox" => (msg!("category", "Scope Box"), msg!("category-plural", "Scope Boxes")),
        "sectionbox" => (msg!("category", "Section Box"), msg!("category-plural", "Section Boxes")),
        "schedule" => (msg!("category", "Schedule"), msg!("category-plural", "Schedules")),
        "view3d" => (msg!("category", "3D View"), msg!("category-plural", "3D Views")),
        "link" => (msg!("category", "Linked Model"), msg!("category-plural", "Linked Models")),
        "pointcloud" => (msg!("category", "Point Cloud"), msg!("category-plural", "Point Clouds")),
        "cadimport" => (msg!("category", "CAD Import"), msg!("category-plural", "CAD Imports")),
        "multicategory" => (msg!("category", "Multi-Category"), msg!("category-plural", "Multi-Category")),
        "circuit" => (msg!("category", "Circuit"), msg!("category-plural", "Circuits")),
        "project" => (msg!("category", "Project Information"), msg!("category-plural", "Project Information")),
        "modelgroup" => (msg!("category", "Model Group"), msg!("category-plural", "Model Groups")),
        "detailgroup" => (msg!("category", "Detail Group"), msg!("category-plural", "Detail Groups")),
        "repeatingdetail" => (msg!("category", "Repeating Detail"), msg!("category-plural", "Repeating Details")),
        other => return other.to_string(),
    };
    let (context, english) = if several { ("category-plural", many) } else { ("category", one) };
    // A category the family editor already names (Casework, Outlets…) is named as it does where the catalogs have no word for it
    // as a category.
    bimcraft_i18n::translated(CATALOGS, get().code(), context, english).map_or_else(|| t(english), |named| named).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn english_is_its_own_key_and_project_terms_have_interface_translations() {
        set(Lang::English);
        assert_eq!((t("Wall Schedule"), t("Wall")), ("Wall Schedule", "Wall"));
        set(Lang::Portuguese);
        assert_eq!((t("Wall Schedule"), t("Arquitetura"), t("Architecture")), ("Tabela de paredes", "Arquitetura", "Arquitetura"));
        assert_eq!(
            tf("roof: the slope `{}` and the overhang `{}` must be numbers", &["x", "y"]),
            "telhado: a inclinação `x` e o beiral `y` precisam ser números"
        );
        assert_eq!((category("wall", true), category("spot", false)), ("Paredes".to_string(), "Elevação de ponto".to_string()));
        set(Lang::Spanish);
        assert_eq!((t("Wall Schedule"), t("Save changes to {}?")), ("Tabla de muros", "¿Guardar los cambios en {}?"));
        assert_eq!((category("room", true), category("viewport", false)), ("Habitaciones".to_string(), "Vista en plano".to_string()));
        set(Lang::Polish);
        assert_eq!(
            (t("Wall Schedule"), t("Architecture"), category("wall", true), category("level", false)),
            ("Zestawienie ścian", "Architektura", "Ściany".to_string(), "Poziom".to_string())
        );
        set(Lang::English);
    }

    #[test]
    fn chinese_has_its_own_words_and_what_it_lacks_is_english() {
        set(Lang::Chinese);
        assert_eq!(
            (t("Architecture"), t("File"), t("Wall Schedule"), t("Copy")),
            ("建筑", "文件", "墙明细表", "复制"),
            "the window's words first, then the core's"
        );
        assert_eq!(tf("Save changes to {}?", &["house"]), "是否将更改保存到 house？");
        assert_eq!((category("wall", true), category("wall", false), category("spot", false)), ("墙".into(), "墙".into(), "高程点".into()));
        assert_eq!(category("dimension3d", true), "dimension3d", "a category without a name is its key, as in the other languages");
        assert_eq!((Lang::Chinese.label(), Lang::Portuguese.label()), ("简体中文", "Português (Brasil)"));
        set(Lang::English);
        assert_eq!(
            (t("Architecture"), Lang::Chinese.label()),
            ("Architecture", "Chinese (Simplified)"),
            "hanzi only once the window can draw them"
        );
    }

    #[test]
    fn traditional_chinese_has_its_own_words_apart_from_the_simplified() {
        set(Lang::TraditionalChinese);
        assert_eq!((t("File"), t("Copy"), t("Architecture"), t("Wall Schedule")), ("檔案", "複製", "建築", "牆明細表"));
        assert_eq!(tf("Save changes to {}?", &["house"]), "是否將更改儲存到 house？");
        assert_eq!(Lang::TraditionalChinese.label(), "繁體中文");
        set(Lang::Chinese);
        assert_eq!((t("File"), t("Copy")), ("文件", "复制"), "Simplified is not touched");
        set(Lang::English);
        assert_eq!(Lang::TraditionalChinese.label(), "Chinese (Traditional)", "hanzi only once the window can draw them");
    }

    #[test]
    fn vietnamese_has_its_own_words_and_names_projects_in_vietnamese() {
        set(Lang::Vietnamese);
        assert_eq!((t("File"), t("Copy"), t("Wall Schedule")), ("Tệp", "Sao chép", "Bảng thống kê tường"));
        assert_eq!(tf("Save changes to {}?", &["house"]), "Lưu các thay đổi vào house?");
        assert_eq!((category("wall", true), category("level", false)), ("Tường".to_string(), "Tầng".to_string()));
        set(Lang::English);
        assert_eq!(
            (Lang::Vietnamese.code(), Lang::Vietnamese.label(), Lang::Vietnamese.project()),
            ("vi", "Tiếng Việt", Language::Vietnamese)
        );
        assert_eq!(Lang::from(Language::Vietnamese), Lang::Vietnamese);
        for code in ["vi", "vi-VN", "vi_VN.UTF-8", "VI", "vietnamese", "Tiếng Việt"] {
            assert_eq!(Lang::from_code(code), Some(Lang::Vietnamese), "{code}");
        }
    }

    #[test]
    fn ukrainian_has_its_own_words_and_names_projects_in_ukrainian() {
        set(Lang::Ukrainian);
        assert_eq!((t("File"), t("Copy"), t("Wall Schedule")), ("Файл", "Копіювати", "Відомість стін"));
        assert_eq!(tf("Save changes to {}?", &["house"]), "Зберегти зміни до house?");
        assert_eq!((category("wall", true), category("level", false)), ("Стіни".to_string(), "Рівень".to_string()));
        set(Lang::English);
        assert_eq!((Lang::Ukrainian.code(), Lang::Ukrainian.label(), Lang::Ukrainian.project()), ("uk", "Українська", Language::Ukrainian));
        assert_eq!(Lang::from(Language::Ukrainian), Lang::Ukrainian);
        for code in ["uk", "uk-UA", "uk_UA.UTF-8", "UK", "ukr", "ukrainian", "Українська", "ua"] {
            assert_eq!(Lang::from_code(code), Some(Lang::Ukrainian), "{code}");
        }
        let path = std::env::temp_dir().join(format!("bimcraft-settings-uk-{}.json", std::process::id()));
        std::fs::write(&path, r#"{"language": "uk"}"#).unwrap();
        assert_eq!(crate::settings::language_in(&path), Some(Lang::Ukrainian));
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn turkish_has_its_own_words_and_names_projects_in_english() {
        set(Lang::Turkish);
        assert_eq!((t("File"), t("Copy"), t("Wall Schedule")), ("Dosya", "Kopyala", "Duvar Metraj Tablosu"));
        assert_eq!(tf("Save changes to {}?", &["house"]), "Değişiklikler house dosyasına kaydedilsin mi?");
        assert_eq!((category("wall", true), category("level", false)), ("Duvarlar".to_string(), "Kat".to_string()));
        set(Lang::English);
        assert_eq!((Lang::Turkish.code(), Lang::Turkish.label(), Lang::Turkish.project()), ("tr", "Türkçe", Language::English));
        for code in ["tr", "tr-TR", "tr_TR.UTF-8", "TR", "turkish", "Türkçe", "turkce"] {
            assert_eq!(Lang::from_code(code), Some(Lang::Turkish), "{code}");
        }
    }

    #[test]
    fn missing_catalog_entries_fall_back_and_categories_use_their_own_contexts() {
        for language in Lang::ALL {
            set(language);
            assert_eq!(t("A new untranslated label"), "A new untranslated label");
            assert_eq!(tf("Untranslated {}", &["value"]), "Untranslated value");
            assert_eq!(tc("missing-context", "Copy"), "Copy");
        }
        set(Lang::Chinese);
        assert_eq!((t("Copy"), tc("missing-context", "Copy")), ("复制", "Copy"));
        // The plural has its own context: it was English until its entry was translated, and is now Chinese.
        assert_eq!((category("link", false), category("link", true)), ("链接模型".to_string(), "链接模型".to_string()));
        set(Lang::English);
    }

    #[test]
    fn a_name_sorts_the_way_a_reader_reads_it() {
        let ordered = ["Áreas", "Bloques", "Cửa đi", "Đường", "Ống", "Ściany", "Stropy", "Walls"];
        for pair in ordered.windows(2) {
            assert!(
                sort_key(pair[0]) < sort_key(pair[1]),
                "{} should come before {}: {:?} vs {:?}",
                pair[0],
                pair[1],
                sort_key(pair[0]),
                sort_key(pair[1])
            );
        }
        assert_eq!(sort_key("Ściany"), "sciany");
        assert_eq!(sort_key("Ống"), "ong");
        assert_eq!(sort_key("Đường"), "duong");
        // Turkish: the dotless ı, and the dotted İ, whose lower case is an i with a combining dot.
        assert_eq!(
            (sort_key("Işık"), sort_key("İzmir"), sort_key("Şişli")),
            ("isik".to_string(), "izmir".to_string(), "sisli".to_string())
        );
    }

    #[test]
    fn the_codes_and_locales_that_mean_simplified_chinese_and_the_ones_that_mean_traditional() {
        for code in ["zh", "zh-CN", "zh_CN.UTF-8", "zh-Hans", "zh_Hans_CN", "zh-SG", "ZH", "chinese", "简体中文"] {
            assert_eq!(Lang::from_code(code), Some(Lang::Chinese), "{code}");
        }
        for code in ["zh-TW", "zh_TW", "zh_HK.UTF-8", "zh-Hant", "zh-Hant-TW", "zh_MO", "繁體中文"] {
            assert_eq!(Lang::from_code(code), Some(Lang::TraditionalChinese), "{code}");
        }
        assert_eq!(
            ["pt-BR", "es_419.UTF-8", "nl-BE", "nl_NL.UTF-8", "en-US", "de", "pl", "pl-PL", ""].map(Lang::from_code),
            [
                Some(Lang::Portuguese),
                Some(Lang::Spanish),
                Some(Lang::Dutch),
                Some(Lang::Dutch),
                Some(Lang::English),
                Some(Lang::German),
                Some(Lang::Polish),
                Some(Lang::Polish),
                None
            ]
        );
        assert_eq!((Lang::Chinese.code(), Lang::Chinese.project()), ("zh", Language::English), "a project is never in Chinese");
        assert_eq!(Lang::from(Language::Swedish), Lang::English, "Swedish is a project language until its interface catalog is added");
        assert_eq!((Lang::TraditionalChinese.code(), Lang::TraditionalChinese.project()), ("zh_TW", Language::English));
        assert_eq!((Lang::Dutch.code(), Lang::Dutch.label(), Lang::Dutch.project()), ("nl", "Nederlands", Language::Dutch));
        assert_eq!((Lang::Italian.code(), Lang::Italian.label(), Lang::Italian.project()), ("it", "Italiano", Language::Italian));
        assert_eq!((Lang::Polish.code(), Lang::Polish.label(), Lang::Polish.project()), ("pl", "Polski", Language::Polish));
        assert_eq!(Lang::ALL.map(|l| Lang::from_code(l.code())), Lang::ALL.map(Some));
    }
}
