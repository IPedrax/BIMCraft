//! Technical Standards (Normas Técnicas): drawing standards that govern line weights, sheet layouts,
//! margins, folding, object styles, and dimensioning conventions.
//!
//! Presets include:
//! - **NBR (Brasil — ABNT)**: NBR 16861 (Linhas e escrita), NBR 16752 (Folhas e leiautes),
//!   NBR 17006 (Princípios de representação / 1º Diedro), NBR 17067 (Dobramento de folha / Módulo A4),
//!   NBR 17068 (Cotagem), NBR 6492 (Documentação técnica de projetos arquitetônicos).
//! - **ISO (International)**: ISO 128 (General principles / lines), ISO 5457 (Drawing sheets),
//!   ISO 129-1 (Dimensioning), ISO 7200 (Title blocks), ISO 3098 (Lettering).
//! - **ANSI / AIA (United States)**: ASME Y14.2 (Line conventions), ASME Y14.1 / Y14.1M (Sheet sizes:
//!   Arch D/C/E, ANSI A-E), ASME Y14.5 (Dimensioning / 3rd angle projection), AIA CAD Guidelines,
//!   and United States National CAD Standard (NCS).
//! - **EN / Eurocodes (European Union)**: EN ISO 128, EN ISO 5457, EN ISO 129, EN ISO 7200, Eurocodes.
//! - **JIS (Japan / Asia)**: JIS Z 8310, JIS B 0001, JIS A 0150 (3rd angle projection).

use std::collections::BTreeMap;
use std::sync::LazyLock;

use serde::{Deserialize, Serialize};

use crate::dims::{DimensionType, Tick};
use crate::pen::{LineWeights, MAX_PEN, Pen, Row, ScalePens};
use crate::styles::ObjectStyle;
use crate::units::Units;

mod ua;
mod vn;

/// A technical standard preset.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum TechnicalStandard {
    /// NBR (Brasil — ABNT): NBR 16861, NBR 16752, NBR 17006, NBR 17067, NBR 17068, NBR 6492.
    #[default]
    #[serde(rename = "nbr")]
    Nbr,
    /// ISO (International): ISO 128, ISO 5457, ISO 129-1, ISO 7200, ISO 3098.
    #[serde(rename = "iso")]
    Iso,
    /// ANSI / AIA (United States): ASME Y14.1, ASME Y14.2, ASME Y14.5, AIA CAD Guidelines, US NCS.
    #[serde(rename = "ansi")]
    Ansi,
    /// EN / Eurocodes (European Union): EN ISO 128, EN ISO 5457, EN ISO 129, EN ISO 7200.
    #[serde(rename = "eu")]
    Eu,
    /// JIS (Japan): JIS Z 8310, JIS B 0001, JIS A 0150.
    #[serde(rename = "jis")]
    Jis,
    /// Ukraine: ДСТУ Б А.2.4-4:2009 (СПДБ), its sheets, line weights, text and annotation types.
    #[serde(rename = "ua")]
    Ua,
    /// Vietnam: TCVN construction drawing conventions (TCVN 5570, TCVN 5671, TCVN 7285, TCVN 7583-1, TCVN 8).
    #[serde(rename = "vn")]
    Vn,
}

/// Orthographic projection angle / method.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProjectionMethod {
    /// First-angle projection (1º Diedro: standard in Brazil NBR 17006, ISO 128, EN/Europe).
    #[serde(alias = "first", alias = "first_angle", alias = "1st")]
    FirstAngle,
    /// Third-angle projection (3º Diedro: standard in USA ANSI/ASME Y14.5, Japan JIS).
    #[serde(alias = "third", alias = "third_angle", alias = "3rd")]
    ThirdAngle,
}

impl ProjectionMethod {
    pub fn name(self) -> &'static str {
        match self {
            ProjectionMethod::FirstAngle => "1st Angle (1º Diedro)",
            ProjectionMethod::ThirdAngle => "3rd Angle (3º Diedro)",
        }
    }
}

/// Sheet margin rules and title block constraints for a standard.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SheetMargins {
    /// Left margin in mm (filing/binding margin: e.g. 25 mm for NBR 16752, 20 mm for ISO 5457, 19.05 mm for ANSI).
    pub left: f64,
    /// Top margin in mm.
    pub top: f64,
    /// Right margin in mm.
    pub right: f64,
    /// Bottom margin in mm.
    pub bottom: f64,
    /// Title block width in mm (e.g. 178 mm for NBR 16752, 180 mm for ISO 7200).
    pub title_width: f64,
    /// Title block height in mm.
    pub title_height: f64,
    /// Whether standard folding marks (NBR 17067) should be drawn on larger sheets.
    pub folding_marks: bool,
}

impl SheetMargins {
    /// The least paper, width and height in mm, that holds the title block inside these margins.
    pub fn least_paper(&self) -> (f64, f64) {
        (self.left + self.title_width + self.right, self.bottom + self.title_height + self.top)
    }
}

/// Dimension terminator style.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Terminator {
    /// 45-degree oblique architectural tick (NBR 17068, NBR 6492, AIA CAD).
    #[default]
    Tick45,
    /// Filled arrowhead (ISO 129-1, ASME Y14.5).
    FilledArrow,
}

/// Dimension text placement.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TextPlacement {
    /// Above the continuous dimension line (NBR 17068, ISO 129-1).
    #[default]
    AboveLine,
    /// Centered within a break in the dimension line (ASME Y14.5).
    InlineBreak,
}

/// Dimension and annotation styling rules.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DimensionStyle {
    pub terminator: Terminator,
    pub text_placement: TextPlacement,
    /// How far the witness line extends past the dimension line (mm on paper, e.g. 2.5 - 3.0 mm).
    pub witness_overshoot_mm: f64,
    /// Gap between measured point and start of witness line (mm on paper, e.g. 1.0 - 2.0 mm).
    pub witness_gap_mm: f64,
    /// Standard dimension text height (mm on paper, e.g. 2.5 mm).
    pub text_height_mm: f64,
}

impl DimensionStyle {
    /// The dimension type this style makes: its terminator, witness gap and overshoot, and text height. Text placement has no
    /// exact field in a project type (Revit puts it in a line break); `InlineBreak` sets the text on the line.
    pub fn dimension_type(&self) -> DimensionType {
        let default = DimensionType::default();
        DimensionType {
            tick: match self.terminator {
                Terminator::Tick45 => Tick::Diagonal,
                Terminator::FilledArrow => Tick::Arrow,
            },
            text_size: self.text_height_mm,
            witness_gap: self.witness_gap_mm,
            witness_extension: self.witness_overshoot_mm,
            text_offset: if self.text_placement == TextPlacement::InlineBreak { 0.0 } else { default.text_offset },
            ..Default::default()
        }
    }
}

impl TechnicalStandard {
    pub const ALL: [TechnicalStandard; 7] = [
        TechnicalStandard::Nbr,
        TechnicalStandard::Iso,
        TechnicalStandard::Ansi,
        TechnicalStandard::Eu,
        TechnicalStandard::Jis,
        TechnicalStandard::Ua,
        TechnicalStandard::Vn,
    ];

    /// Short code: nbr, iso, ansi, eu, jis, ua, vn.
    pub fn code(self) -> &'static str {
        match self {
            TechnicalStandard::Nbr => "nbr",
            TechnicalStandard::Iso => "iso",
            TechnicalStandard::Ansi => "ansi",
            TechnicalStandard::Eu => "eu",
            TechnicalStandard::Jis => "jis",
            TechnicalStandard::Ua => "ua",
            TechnicalStandard::Vn => "vn",
        }
    }

    /// Parse code string into standard.
    pub fn from_code(s: &str) -> Option<TechnicalStandard> {
        match s.trim().to_lowercase().as_str() {
            "nbr" | "abnt" | "brasil" | "brazil" => Some(TechnicalStandard::Nbr),
            "iso" | "international" => Some(TechnicalStandard::Iso),
            "ansi" | "asme" | "aia" | "us" | "usa" => Some(TechnicalStandard::Ansi),
            "eu" | "en" | "euro" | "europe" => Some(TechnicalStandard::Eu),
            "jis" | "japan" => Some(TechnicalStandard::Jis),
            "ua" | "dstu" | "ukraine" | "ukr" | "дсту" => Some(TechnicalStandard::Ua),
            "vn" | "vi" | "tcvn" | "vietnam" => Some(TechnicalStandard::Vn),
            _ => None,
        }
    }

    /// Display label for the standard.
    pub fn label(self) -> &'static str {
        match self {
            TechnicalStandard::Nbr => "NBR (Brasil — ABNT)",
            TechnicalStandard::Iso => "ISO (International)",
            TechnicalStandard::Ansi => "ANSI / AIA (United States)",
            TechnicalStandard::Eu => "EN / Eurocodes (European Union)",
            TechnicalStandard::Jis => "JIS (Japan)",
            TechnicalStandard::Ua => "UA — DSTU B A.2.4-4:2009 (Ukraine)",
            TechnicalStandard::Vn => "VN — TCVN 5671 / 5570 (Vietnam)",
        }
    }

    /// Short display name for tags or ribbons.
    pub fn short_name(self) -> &'static str {
        match self {
            TechnicalStandard::Nbr => "NBR",
            TechnicalStandard::Iso => "ISO",
            TechnicalStandard::Ansi => "ANSI",
            TechnicalStandard::Eu => "EN/EU",
            TechnicalStandard::Jis => "JIS",
            TechnicalStandard::Ua => "UA",
            TechnicalStandard::Vn => "VN",
        }
    }

    /// Full formal name.
    pub fn name(self) -> &'static str {
        match self {
            TechnicalStandard::Nbr => "Normas Brasileiras (ABNT / NBR)",
            TechnicalStandard::Iso => "International Organization for Standardization (ISO)",
            TechnicalStandard::Ansi => "American National Standards (ANSI / ASME / AIA)",
            TechnicalStandard::Eu => "European Standards (CEN / EN / Eurocodes)",
            TechnicalStandard::Jis => "Japanese Industrial Standards (JIS)",
            TechnicalStandard::Ua => "DSTU B A.2.4-4:2009 — SPDB. Basic requirements for design and working documentation",
            TechnicalStandard::Vn => "TCVN — Vietnamese Construction Drawing Standards (TCVN 5570 / TCVN 5671)",
        }
    }

    /// Geographic region.
    pub fn region(self) -> &'static str {
        match self {
            TechnicalStandard::Nbr => "Brasil",
            TechnicalStandard::Iso => "International / Global",
            TechnicalStandard::Ansi => "United States",
            TechnicalStandard::Eu => "European Union",
            TechnicalStandard::Jis => "Japan",
            TechnicalStandard::Ua => "Ukraine",
            TechnicalStandard::Vn => "Vietnam",
        }
    }

    /// Governing normalization body.
    pub fn governing_body(self) -> &'static str {
        match self {
            TechnicalStandard::Nbr => "ABNT — Associação Brasileira de Normas Técnicas",
            TechnicalStandard::Iso => "ISO — International Organization for Standardization",
            TechnicalStandard::Ansi => "ANSI / ASME / AIA (American Institute of Architects)",
            TechnicalStandard::Eu => "CEN — European Committee for Standardization",
            TechnicalStandard::Jis => "JISC — Japanese Industrial Standards Committee",
            TechnicalStandard::Ua => "Мінрегіон України / ДП «УкрНДІпроект»",
            TechnicalStandard::Vn => "MOST / Bộ Xây dựng (TCVN)",
        }
    }

    /// Specific reference standard documents included in this preset.
    pub fn reference_standards(self) -> &'static [&'static str] {
        match self {
            TechnicalStandard::Nbr => &[
                "NBR 16861: Desenho técnico — Requisitos para representação de linhas e escrita",
                "NBR 16752: Desenho técnico — Formatos de folhas de desenho e leiautes (Margem 25 mm)",
                "NBR 17006: Desenho técnico — Princípios gerais de representação (1º Diedro)",
                "NBR 17067: Desenho técnico — Dobramento de folhas (Módulo final A4)",
                "NBR 17068: Desenho técnico — Cotagem (Regras de linhas e texto)",
                "NBR 6492: Documentação técnica para projetos arquitetônicos",
            ],
            TechnicalStandard::Iso => &[
                "ISO 128: Technical product documentation — General principles of representation",
                "ISO 5457: Technical product documentation — Sizes and layout of drawing sheets",
                "ISO 129-1: Technical product documentation — Presentation of dimensions and tolerances",
                "ISO 7200: Technical product documentation — Data fields in title blocks",
                "ISO 3098: Technical product documentation — Lettering",
                "ISO 7518 / ISO 7519: Technical drawings — Construction drawings",
            ],
            TechnicalStandard::Ansi => &[
                "ASME Y14.2: Line Conventions and Lettering",
                "ASME Y14.1 / Y14.1M: Drawing Sheet Size and Format (Arch & ANSI)",
                "ASME Y14.5: Dimensioning and Tolerancing (3rd Angle Projection)",
                "AIA CAD Guidelines: Layer Guidelines, Line Weights, and Sheet Layouts",
                "United States National CAD Standard (NCS)",
            ],
            TechnicalStandard::Eu => &[
                "EN ISO 128: Princípios gerais de representação técnica",
                "EN ISO 5457: Formatos e leiautes de folhas de desenho",
                "EN ISO 129: Indicação de cotas e tolerâncias",
                "EN ISO 7200: Campos de dados em legendas de desenho",
                "EN 1990 — EN 1999: Eurocodes (Regras de dimensionamento e documentação)",
            ],
            TechnicalStandard::Jis => &[
                "JIS Z 8310: Princípios gerais de desenho técnico",
                "JIS B 0001: Desenho técnico e documentação mecânica",
                "JIS A 0150: Desenhos para arquitetura e construção",
            ],
            TechnicalStandard::Ua => &[
                "ДСТУ Б А.2.4-4:2009: СПДБ. Основні вимоги до проектної та робочої документації",
                "ДСТУ Б А.2.4-7:2009: СПДБ. Правила виконання архітектурно-будівельних робочих креслень",
                "ДСТУ Б А.2.4-6:2009: СПДБ. Правила виконання конструктивних креслень",
                "ДСТУ Б А.2.4-10:2009: СПДБ. Правила виконання специфікацій",
                "ДБН А.2.2-3:2014: Склад та зміст проектної документації на будівництво",
            ],
            TechnicalStandard::Vn => &[
                "TCVN 5570:2012: Hệ thống tài liệu thiết kế xây dựng — Ký hiệu quy ước trên bản vẽ",
                "TCVN 5671:2012: Hệ thống tài liệu thiết kế xây dựng — Hồ sơ thiết kế kiến trúc",
                "TCVN 7285:2003 (ISO 5457): Tài liệu kỹ thuật sản phẩm — Khổ giấy và trình bày tờ bản vẽ",
                "TCVN 7583-1 (ISO 129-1): Bản vẽ kỹ thuật — Thể hiện kích thước và dung sai",
                "TCVN 8:2002: Bản vẽ kỹ thuật — Nguyên tắc chung biểu diễn (nét vẽ)",
            ],
        }
    }

    /// Summary description explaining the standard rules.
    pub fn description(self) -> &'static str {
        match self {
            TechnicalStandard::Nbr => {
                "Normas ABNT brasileiras completas: NBR 16861 (espessuras escalonadas em raiz de 2), \
                 NBR 16752 (margem esquerda de 25 mm para fixação, legenda de 178 mm), NBR 17006 (1º diedro), \
                 NBR 17067 (marcas de dobra para arquivamento A4), NBR 17068 (cotagem com ticks a 45° acima da linha) \
                 e NBR 6492 (hierarquia de alvenarias e elementos arquitetônicos cortados a 0.50 mm)."
            }
            TechnicalStandard::Iso => {
                "Normas técnicas internacionais ISO: ISO 128 (grupo métrico de espessuras de linha, 1º ângulo), \
                 ISO 5457 (folhas métricas A0 a A4 com margem de arquivamento de 20 mm), ISO 129-1 (cotagem métrica \
                 com setas cheias ou traços), e ISO 7200 (legenda de 180 mm)."
            }
            TechnicalStandard::Ansi => {
                "Padrões americanos ANSI / ASME / AIA: ASME Y14.2 (espessuras em polegadas e NCS), ASME Y14.1 / AIA \
                 (formatos arquitetônicos Arch D, Arch C, Arch E e ANSI A-E), ASME Y14.5 (projeção no 3º diedro, \
                 cotagem com texto centralizado ou sobre a linha), unidades em pés e polegadas fracionárias (ft-in)."
            }
            TechnicalStandard::Eu => {
                "Normas europeias harmonizadas EN ISO e Eurocodes: EN ISO 128 e 5457 (formatos métricos, 1º diedro, \
                 margem de arquivamento de 20 mm), EN ISO 129 (cotagem com vírgula decimal) e regras construtivas dos Eurocodes."
            }
            TechnicalStandard::Jis => {
                "Normas industriais japonesas (JIS): JIS Z 8310 e JIS A 0150 (projeção no 3º diedro, formatos métricos A0 a A4, \
                 espessuras métricas padronizadas)."
            }
            TechnicalStandard::Ua => {
                "Український пресет ДСТУ Б А.2.4-4:2009 (СПДБ): формати A0–A4 з полями 20/5/5/5 мм і штампом 185 × 55 мм, \
                 веса ліній, стилі об'єктів, типи тексту, розмірний тип, головки розрізів (1—1) і фасадів (А—А), рівні \
                 (±0.000) та позначки в рамці. Стартові значення пресета, а не сертифікація ДСТУ."
            }
            TechnicalStandard::Vn => {
                "Vietnamese TCVN construction drafting preset (TCVN 5570 / TCVN 5671 / TCVN 7285): metric A0-A4 sheets \
                 (20 mm filing margin, 10 mm borders on A0-A1, 5 mm on A2-A4, 185 x 45 mm title block), 1st-angle \
                 projection, oblique 45-degree dim ticks above line, section cuts (1—1) and metre-precision level heads. \
                 Starting defaults from public standard summaries; not a TCVN certification."
            }
        }
    }

    /// Projection method (1st angle vs 3rd angle).
    pub fn projection_method(self) -> ProjectionMethod {
        match self {
            TechnicalStandard::Nbr | TechnicalStandard::Iso | TechnicalStandard::Eu | TechnicalStandard::Ua | TechnicalStandard::Vn => {
                ProjectionMethod::FirstAngle
            }
            TechnicalStandard::Ansi | TechnicalStandard::Jis => ProjectionMethod::ThirdAngle,
        }
    }

    /// Default unit system suggested by this standard.
    pub fn default_units(self) -> Units {
        match self {
            TechnicalStandard::Nbr => Units::Metres,
            TechnicalStandard::Ansi => Units::FeetInches,
            TechnicalStandard::Iso
            | TechnicalStandard::Eu
            | TechnicalStandard::Jis
            | TechnicalStandard::Ua
            | TechnicalStandard::Vn => Units::Millimetres,
        }
    }

    /// Default sheet size for new projects or new sheets.
    pub fn default_sheet_size(self) -> &'static str {
        match self {
            TechnicalStandard::Nbr => "A1",
            TechnicalStandard::Ansi => "ARCH D",
            TechnicalStandard::Iso
            | TechnicalStandard::Eu
            | TechnicalStandard::Jis
            | TechnicalStandard::Ua
            | TechnicalStandard::Vn => "A3",
        }
    }

    /// Sheet margins and title block constraints for `size`.
    pub fn sheet_margins(self, size: &str) -> SheetMargins {
        let size_upper = crate::model::paper_name(size);
        match self {
            TechnicalStandard::Nbr => {
                // NBR 16752: Margem esquerda de 25 mm em todos os formatos.
                // Outras margens: 10 mm para A0 e A1; 7 mm para A2, A3 e A4.
                let other = if matches!(size_upper.as_str(), "A0" | "A1") { 10.0 } else { 7.0 };
                let folding_marks = matches!(size_upper.as_str(), "A0" | "A1" | "A2" | "A3");
                SheetMargins {
                    left: 25.0,
                    top: other,
                    right: other,
                    bottom: other,
                    title_width: 178.0, // NBR 16752: max 178 mm
                    title_height: 40.0,
                    folding_marks,
                }
            }
            TechnicalStandard::Iso | TechnicalStandard::Eu => {
                // ISO 5457: Filing margin on left 20 mm, others 10 mm (or 7mm for A4).
                let other = if size_upper == "A4" { 7.0 } else { 10.0 };
                SheetMargins {
                    left: 20.0,
                    top: other,
                    right: other,
                    bottom: other,
                    title_width: 180.0, // ISO 7200
                    title_height: 40.0,
                    folding_marks: false,
                }
            }
            TechnicalStandard::Ansi => {
                // ASME Y14.1 / AIA NCS: 0.75 in (19.05 mm) left binding margin, 0.5 in (12.7 mm) other borders.
                SheetMargins {
                    left: 19.05,
                    top: 12.7,
                    right: 12.7,
                    bottom: 12.7,
                    title_width: 180.0,
                    title_height: 40.0,
                    folding_marks: false,
                }
            }
            TechnicalStandard::Jis => {
                let other = if size_upper == "A4" { 5.0 } else { 10.0 };
                SheetMargins {
                    left: 20.0,
                    top: other,
                    right: other,
                    bottom: other,
                    title_width: 180.0,
                    title_height: 40.0,
                    folding_marks: false,
                }
            }
            TechnicalStandard::Ua => ua::sheet_margins(&size_upper),
            TechnicalStandard::Vn => vn::sheet_margins(&size_upper),
        }
    }

    /// Line weights table (model scales and annotation) conforming to this standard.
    pub fn line_weights(self, units: Units) -> LineWeights {
        match self {
            TechnicalStandard::Ua => ua::line_weights(units),
            TechnicalStandard::Vn => vn::line_weights(units),
            TechnicalStandard::Nbr => {
                // NBR 16861 line series:
                // 0.13, 0.15, 0.18, 0.20, 0.25, 0.30, 0.35, 0.40, 0.50, 0.60, 0.70, 0.80, 1.00, 1.20, 1.40, 2.00
                const NBR_WIDTHS: [f64; MAX_PEN as usize] =
                    [0.13, 0.15, 0.18, 0.20, 0.25, 0.30, 0.35, 0.40, 0.50, 0.60, 0.70, 0.80, 1.00, 1.20, 1.40, 2.00];
                let scales: &[f64] = &[10.0, 20.0, 25.0, 50.0, 100.0, 200.0, 500.0];
                let row = |k: f64| -> Row {
                    let mut r = [0.0; MAX_PEN as usize];
                    for (w, base) in r.iter_mut().zip(&NBR_WIDTHS) {
                        *w = ((base * k * 100.0).round() / 100.0).clamp(0.01, 20.0);
                    }
                    r
                };
                LineWeights {
                    model: scales.iter().map(|&n| ScalePens { scale: n, widths: row((100.0 / n).powf(0.25)) }).collect(),
                    annotation: NBR_WIDTHS,
                }
            }
            TechnicalStandard::Ansi => {
                // ASME Y14.2 & AIA NCS imperial line weights
                LineWeights::default_for(if units.imperial() { units } else { Units::FeetInches })
            }
            TechnicalStandard::Iso | TechnicalStandard::Eu | TechnicalStandard::Jis => LineWeights::default_for(Units::Millimetres),
        }
    }

    /// Object styles (category projection and cut pen assignments) conforming to this standard.
    pub fn object_styles(self) -> BTreeMap<&'static str, ObjectStyle> {
        let mut map = BTreeMap::new();
        match self {
            TechnicalStandard::Ua => return ua::object_styles(),
            TechnicalStandard::Vn => return vn::object_styles(),
            TechnicalStandard::Nbr => {
                // NBR 6492: Documentação técnica para projetos arquitetônicos
                // Hierarquia clássica brasileira:
                // - Linha grossa (0.50 mm - Pen 10): alvenarias cortadas, pisos cortados, escadas cortadas.
                // - Linha muito grossa (0.70 mm - Pen 12): elementos estruturais cortados (pilares, vigas de concreto).
                // - Linha média (0.35 mm - Pen 7): esquadrias cortadas (portas, janelas), guarda-corpos.
                // - Linha fina / projeção (0.18 mm / 0.20 mm - Pen 3 ou 4): esquadrias vistas, projeções.
                // - Linha média-fina (0.25 mm - Pen 5): contornos de piso em vista, degraus em vista.
                map.insert("wall", ObjectStyle { projection: Pen(4), cut: Pen(10) }); // 0.20mm / 0.50mm
                map.insert("column", ObjectStyle { projection: Pen(5), cut: Pen(12) }); // 0.25mm / 0.70mm
                map.insert("floor", ObjectStyle { projection: Pen(4), cut: Pen(10) }); // 0.20mm / 0.50mm
                map.insert("roof", ObjectStyle { projection: Pen(5), cut: Pen(10) }); // 0.25mm / 0.50mm
                map.insert("door", ObjectStyle { projection: Pen(3), cut: Pen(7) }); // 0.18mm / 0.35mm
                map.insert("window", ObjectStyle { projection: Pen(3), cut: Pen(7) }); // 0.18mm / 0.35mm
                map.insert("railing", ObjectStyle { projection: Pen(5), cut: Pen(7) }); // 0.25mm / 0.35mm
                map.insert("stair", ObjectStyle { projection: Pen(5), cut: Pen(10) }); // 0.25mm / 0.50mm
                map.insert("beam", ObjectStyle { projection: Pen(5), cut: Pen(12) }); // 0.25mm / 0.70mm
                map.insert("footing", ObjectStyle { projection: Pen(5), cut: Pen(10) }); // 0.25mm / 0.50mm
                map.insert("ceiling", ObjectStyle { projection: Pen(3), cut: Pen(7) }); // 0.18mm / 0.35mm
                map.insert("mass", ObjectStyle { projection: Pen(5), cut: Pen(5) }); // 0.25mm / 0.25mm
            }
            TechnicalStandard::Ansi => {
                // AIA CAD Layering & National CAD Standard
                map.insert("wall", ObjectStyle { projection: Pen(4), cut: Pen(10) });
                map.insert("column", ObjectStyle { projection: Pen(5), cut: Pen(11) });
                map.insert("floor", ObjectStyle { projection: Pen(4), cut: Pen(8) });
                map.insert("roof", ObjectStyle { projection: Pen(4), cut: Pen(10) });
                map.insert("door", ObjectStyle { projection: Pen(2), cut: Pen(6) });
                map.insert("window", ObjectStyle { projection: Pen(2), cut: Pen(6) });
                map.insert("railing", ObjectStyle { projection: Pen(4), cut: Pen(7) });
                map.insert("stair", ObjectStyle { projection: Pen(4), cut: Pen(9) });
                map.insert("beam", ObjectStyle { projection: Pen(4), cut: Pen(11) });
                map.insert("footing", ObjectStyle { projection: Pen(4), cut: Pen(9) });
                map.insert("ceiling", ObjectStyle { projection: Pen(2), cut: Pen(6) });
                map.insert("mass", ObjectStyle { projection: Pen(4), cut: Pen(4) });
            }
            TechnicalStandard::Iso | TechnicalStandard::Eu | TechnicalStandard::Jis => {
                // ISO 128 standard defaults
                map.insert("wall", ObjectStyle { projection: Pen(4), cut: Pen(10) });
                map.insert("column", ObjectStyle { projection: Pen(4), cut: Pen(10) });
                map.insert("floor", ObjectStyle { projection: Pen(4), cut: Pen(10) });
                map.insert("roof", ObjectStyle { projection: Pen(4), cut: Pen(10) });
                map.insert("door", ObjectStyle { projection: Pen(4), cut: Pen(6) });
                map.insert("window", ObjectStyle { projection: Pen(4), cut: Pen(6) });
                map.insert("railing", ObjectStyle { projection: Pen(6), cut: Pen(10) });
                map.insert("stair", ObjectStyle { projection: Pen(4), cut: Pen(10) });
                map.insert("beam", ObjectStyle { projection: Pen(4), cut: Pen(10) });
                map.insert("footing", ObjectStyle { projection: Pen(4), cut: Pen(10) });
                map.insert("ceiling", ObjectStyle { projection: Pen(4), cut: Pen(6) });
                map.insert("mass", ObjectStyle { projection: Pen(4), cut: Pen(4) });
            }
        }
        map
    }

    /// Dimension and annotation styling rules.
    pub fn dimension_style(self) -> DimensionStyle {
        match self {
            TechnicalStandard::Ua => ua::dimension_style(),
            TechnicalStandard::Vn => vn::dimension_style(),
            TechnicalStandard::Nbr => DimensionStyle {
                terminator: Terminator::Tick45,           // NBR 17068: traço oblíquo a 45°
                text_placement: TextPlacement::AboveLine, // NBR 17068: texto acima da linha de cota
                witness_overshoot_mm: 3.0,                // NBR 17068: prolongamento de 2 mm a 3 mm
                witness_gap_mm: 2.0,                      // NBR 17068: afastamento de 1 mm a 2 mm
                text_height_mm: 2.5,                      // NBR 16861: altura nominal de texto 2.5 mm
            },
            TechnicalStandard::Iso | TechnicalStandard::Eu => DimensionStyle {
                terminator: Terminator::Tick45,
                text_placement: TextPlacement::AboveLine,
                witness_overshoot_mm: 3.0,
                witness_gap_mm: 2.0,
                text_height_mm: 2.5,
            },
            TechnicalStandard::Ansi => DimensionStyle {
                terminator: Terminator::Tick45,
                text_placement: TextPlacement::InlineBreak, // ASME Y14.5: centered in line break
                witness_overshoot_mm: 3.2,                  // ~1/8 in
                witness_gap_mm: 1.6,                        // ~1/16 in
                text_height_mm: 2.4,                        // ~3/32 in
            },
            TechnicalStandard::Jis => DimensionStyle {
                terminator: Terminator::FilledArrow,
                text_placement: TextPlacement::AboveLine,
                witness_overshoot_mm: 2.5,
                witness_gap_mm: 2.0,
                text_height_mm: 2.5,
            },
        }
    }
}

/// The most standards a project holds.
pub const MAX_STANDARDS: usize = 100;
/// The most sheet sizes a standard defines.
pub const MAX_SHEET_SIZES: usize = 64;
/// The most reference documents a standard names.
pub const MAX_REFERENCES: usize = 32;
/// The most characters a standard's description holds: a preset's citations are longer than a name's line.
pub const MAX_DESCRIPTION: usize = 2_000;
/// The most text types a standard owns.
pub const MAX_TEXT_TYPES: usize = 1_000;

/// What a standard is based on, for "Based on …": it changes nothing a standard does.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StandardBase {
    /// A built-in standard it was copied from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub builtin: Option<TechnicalStandard>,
    /// Another standard of the project it was copied from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom: Option<String>,
}

impl StandardBase {
    /// The built-in standard it bases on, directly or through another copy of the project's.
    pub fn builtin(&self) -> Option<TechnicalStandard> {
        self.builtin
    }

    /// What's wrong with it, if anything: both a built-in and a custom one, or neither.
    pub fn check(&self) -> Result<(), String> {
        match (self.builtin, self.custom.as_deref()) {
            (Some(_), Some(custom)) => Err(format!("a standard is based on one standard, not both a built-in one and `{custom}`")),
            (None, None) => Err("a standard is based on a built-in standard or one of the project's, not neither".into()),
            _ => Ok(()),
        }
    }
}

/// A technical standard as a complete definition: what its presets have, and what a copy of the project's may change.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StandardDefinition {
    /// Its name: the project names it, a built-in one has its own.
    pub name: String,
    /// What it was copied from, for showing "Based on …"; none for a built-in one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<StandardBase>,
    #[serde(default)]
    pub region: String,
    #[serde(default)]
    pub governing_body: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub references: Vec<String>,
    #[serde(default)]
    pub description: String,
    pub projection: ProjectionMethod,
    pub default_units: Units,
    /// Its sheet margins, by paper size: A0 to A4 and the sizes it also names.
    #[serde(default)]
    pub sheets: BTreeMap<String, SheetMargins>,
    pub line_weights: LineWeights,
    #[serde(default)]
    pub object_styles: BTreeMap<String, ObjectStyle>,
    pub dimension_style: DimensionStyle,
    /// The name of the dimension type the standard owns; none, its name and " – Standard".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dimension_type_name: Option<String>,
    /// The dimension type the standard owns: every setting a project dimension type has.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dimension_type: Option<DimensionType>,
    /// The name of the level head the standard adopts, among its `level_heads`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level_type_name: Option<String>,
    /// The name of the spot elevation the standard adopts, among its `spot_elevations`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spot_type_name: Option<String>,
    /// The level heads it owns, by the name of the type in the project.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub level_heads: BTreeMap<String, crate::elevation_types::LevelType>,
    /// The spot elevations it owns, by the name of the type in the project.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub spot_elevations: BTreeMap<String, crate::elevation_types::SpotElevationType>,
    /// The section types it owns, by the name of the type in the project.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub section_types: BTreeMap<String, crate::headings::SectionType>,
    /// The elevation types it owns, by the name of the type in the project.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub elevation_types: BTreeMap<String, crate::headings::ElevationType>,
    /// The name of the section type the standard adopts, among its `section_types`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section_type_name: Option<String>,
    /// The name of the elevation type the standard adopts, among its `elevation_types`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elevation_type_name: Option<String>,
    /// The text types it owns, by the name of the type in the project.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub text_types: BTreeMap<String, crate::text::TextType>,
    /// The name of the text type the standard adopts, among its `text_types`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_type_name: Option<String>,
    /// The annotation families it owns, by the name of the family in the project: the heads its section, elevation,
    /// level and spot types may draw.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub annotation_families: BTreeMap<String, crate::family::Family>,
    /// The name of the title block it owns: the basic inscription a sheet draws when it names none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title_block_name: Option<String>,
    /// The title block it owns: its box, lines, lettering and fields.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title_block: Option<crate::titleblock::TitleBlock>,
}

/// What's wrong with a text a standard holds, if anything.
fn check_text(what: &str, value: &str, max: usize) -> Result<(), String> {
    if value.chars().count() > max || value.chars().any(char::is_control) {
        return Err(format!("{what} is one line of up to {max} characters"));
    }
    Ok(())
}

impl StandardDefinition {
    /// The dimension type this standard owns: its name and the type its [`DimensionStyle`] makes.
    pub fn standard_dimension(&self) -> (String, DimensionType) {
        let name =
            self.dimension_type_name.clone().filter(|name| !name.trim().is_empty()).unwrap_or_else(|| format!("{} – Standard", self.name));
        (name, self.dimension_type.clone().unwrap_or_else(|| self.dimension_style.dimension_type()))
    }

    /// The level head this standard adopts: the one it names, else its `Level Head`, else the first it owns.
    pub fn adopted_level_head(&self) -> Option<(&String, &crate::elevation_types::LevelType)> {
        if let Some(name) = &self.level_type_name
            && let Some(found) = self.level_heads.get_key_value(name)
        {
            return Some(found);
        }
        self.level_heads.get_key_value(crate::elevation_types::DEFAULT_LEVEL).or_else(|| self.level_heads.iter().next())
    }

    /// The spot elevation this standard adopts: the one it names, else its `Spot Elevation`, else the first it owns.
    pub fn adopted_spot_elevation(&self) -> Option<(&String, &crate::elevation_types::SpotElevationType)> {
        if let Some(name) = &self.spot_type_name
            && let Some(found) = self.spot_elevations.get_key_value(name)
        {
            return Some(found);
        }
        self.spot_elevations.get_key_value(crate::elevation_types::DEFAULT_SPOT).or_else(|| self.spot_elevations.iter().next())
    }

    /// The section type this standard adopts: the one it names, else the project's default, else the first it owns.
    pub fn adopted_section_type(&self) -> Option<(&String, &crate::headings::SectionType)> {
        if let Some(name) = &self.section_type_name
            && let Some(found) = self.section_types.get_key_value(name)
        {
            return Some(found);
        }
        self.section_types.get_key_value(crate::headings::DEFAULT_SECTION).or_else(|| self.section_types.iter().next())
    }

    /// The elevation type this standard adopts: the one it names, else the project's default, else the first it owns.
    pub fn adopted_elevation_type(&self) -> Option<(&String, &crate::headings::ElevationType)> {
        if let Some(name) = &self.elevation_type_name
            && let Some(found) = self.elevation_types.get_key_value(name)
        {
            return Some(found);
        }
        self.elevation_types.get_key_value(crate::headings::DEFAULT_ELEVATION).or_else(|| self.elevation_types.iter().next())
    }

    /// The text type this standard adopts for annotations and dimensions: the one it names, else its first.
    pub fn adopted_text_type(&self) -> Option<(&String, &crate::text::TextType)> {
        if let Some(name) = &self.text_type_name
            && let Some(found) = self.text_types.get_key_value(name)
        {
            return Some(found);
        }
        self.text_types.iter().next()
    }

    /// The annotation family `name` it owns, if it does.
    pub fn annotation_family(&self, name: &str) -> Option<&crate::family::Family> {
        self.annotation_families.get(name)
    }

    /// The title block it owns, its name and it: `<name> – Title Block` when it names no name.
    pub fn adopted_title_block(&self) -> Option<(&str, &crate::titleblock::TitleBlock)> {
        let block = self.title_block.as_ref()?;
        let name = self.title_block_name.as_deref().filter(|n| !n.trim().is_empty()).unwrap_or("Title Block");
        Some((name, block))
    }

    /// What's wrong with it, if anything: its texts, its sheets inside their paper, its pens and its types.
    pub fn check(&self) -> Result<(), String> {
        let who = format!("technical standard `{}`", self.name);
        check_text(&format!("{who}: its name"), &self.name, crate::model::MAX_TEXT)?;
        if self.name.trim().is_empty() {
            return Err(format!("{who}: its name is empty"));
        }
        for (what, text) in [("region", &self.region), ("governing body", &self.governing_body)] {
            check_text(&format!("{who}: its {what}"), text, crate::model::MAX_TEXT)?;
        }
        check_text(&format!("{who}: its description"), &self.description, MAX_DESCRIPTION)?;
        if let Some(name) = &self.dimension_type_name {
            check_text(&format!("{who}: its dimension type's name"), name, crate::model::MAX_TEXT)?;
            if name.trim().is_empty() {
                return Err(format!("{who}: its dimension type's name is empty"));
            }
        }
        if let Some(t) = &self.dimension_type {
            let (name, _) = self.standard_dimension();
            t.check(&name).map_err(|e| format!("{who}: {e}"))?;
        }
        for (what, name, holds) in [
            ("level head", &self.level_type_name, self.level_heads.contains_key(self.level_type_name.as_deref().unwrap_or(""))),
            ("spot elevation", &self.spot_type_name, self.spot_elevations.contains_key(self.spot_type_name.as_deref().unwrap_or(""))),
            ("section type", &self.section_type_name, self.section_types.contains_key(self.section_type_name.as_deref().unwrap_or(""))),
            (
                "elevation type",
                &self.elevation_type_name,
                self.elevation_types.contains_key(self.elevation_type_name.as_deref().unwrap_or("")),
            ),
            ("text type", &self.text_type_name, self.text_types.contains_key(self.text_type_name.as_deref().unwrap_or(""))),
        ] {
            if let Some(name) = name {
                check_text(&format!("{who}: the name of its adopted {what}"), name, crate::model::MAX_TEXT)?;
                if !holds {
                    return Err(format!("{who}: its adopted {what} `{name}` isn't one of its own"));
                }
            }
        }
        if let Some(base) = &self.base {
            base.check().map_err(|e| format!("{who}: {e}"))?;
        }
        if self.references.len() > MAX_REFERENCES {
            return Err(format!("{who}: it names {} references; it holds up to {MAX_REFERENCES}", self.references.len()));
        }
        for r in &self.references {
            check_text(&format!("{who}: a reference"), r, crate::model::MAX_TEXT)?;
        }
        if self.sheets.is_empty() || self.sheets.len() > MAX_SHEET_SIZES {
            return Err(format!("{who}: it has {} sheet sizes; it holds 1 to {MAX_SHEET_SIZES}", self.sheets.len()));
        }
        for size in ["A0", "A1", "A2", "A3", "A4"] {
            if !self.sheets.contains_key(size) {
                return Err(format!("{who}: it has no `{size}` sheet size; a standard defines A0 to A4"));
            }
        }
        for (size, m) in &self.sheets {
            let Some(paper) = crate::model::paper(size) else {
                return Err(format!("{who}: `{size}` isn't a paper size"));
            };
            let values = [
                ("left", m.left),
                ("top", m.top),
                ("right", m.right),
                ("bottom", m.bottom),
                ("title width", m.title_width),
                ("title height", m.title_height),
            ];
            for (what, value) in values {
                if !(value.is_finite() && (0.0..=crate::model::MAX_PAPER).contains(&value)) {
                    return Err(format!("{who}: its {what} margin, {value} mm, isn't from 0 to {} mm", crate::model::MAX_PAPER));
                }
            }
            if m.left + m.title_width + m.right > paper.0 + 1e-6 || m.bottom + m.title_height + m.top > paper.1 + 1e-6 {
                return Err(format!(
                    "{who}: its margins and title block, {} x {} mm, don't fit inside {size}, {} x {} mm",
                    m.left + m.title_width + m.right,
                    m.bottom + m.title_height + m.top,
                    paper.0,
                    paper.1
                ));
            }
        }
        self.line_weights.check().map_err(|e| format!("{who}: {e}"))?;
        for (category, style) in &self.object_styles {
            crate::styles::known_standard(category).map_err(|e| format!("{who}: {e}"))?;
            style.check(category).map_err(|e| format!("{who}: {e}"))?;
        }
        for (what, n, most) in [
            ("level heads", self.level_heads.len(), crate::elevation_types::MAX_TYPES),
            ("spot elevations", self.spot_elevations.len(), crate::elevation_types::MAX_TYPES),
        ] {
            if n > most {
                return Err(format!("{who}: it has {n} {what}; it holds up to {most}"));
            }
        }
        for (n, t) in &self.level_heads {
            t.check(n).map_err(|e| format!("{who}: {e}"))?;
        }
        for (n, t) in &self.spot_elevations {
            t.check(n).map_err(|e| format!("{who}: {e}"))?;
        }
        for (what, n, most) in [
            ("section types", self.section_types.len(), crate::headings::MAX_TYPES),
            ("elevation types", self.elevation_types.len(), crate::headings::MAX_TYPES),
            ("text types", self.text_types.len(), MAX_TEXT_TYPES),
        ] {
            if n > most {
                return Err(format!("{who}: it has {n} {what}; it holds up to {most}"));
            }
        }
        for (n, t) in &self.section_types {
            t.check(n).map_err(|e| format!("{who}: {e}"))?;
        }
        for (n, t) in &self.elevation_types {
            t.check(n).map_err(|e| format!("{who}: {e}"))?;
        }
        for (n, t) in &self.text_types {
            t.check(n).map_err(|e| format!("{who}: {e}"))?;
        }
        for (n, family) in &self.annotation_families {
            if !family.category.is_annotation() {
                return Err(format!("{who}: annotation family `{n}` isn't of the Annotation category"));
            }
            family.check(&|_| true).map_err(|e| format!("{who}: annotation family `{n}`: {e}"))?;
        }
        // The heading of each type names a family the standard owns, when it names one.
        let held = |name: &str| self.annotation_families.is_empty() || self.annotation_families.contains_key(name);
        let heading = |h: &crate::headings::Heading, what: &str| -> Result<(), String> {
            if let Some(family) = &h.family
                && !held(&family.family)
            {
                return Err(format!("{who}: {what} names annotation family `{}`, which it doesn't own", family.family));
            }
            Ok(())
        };
        for (n, t) in &self.section_types {
            heading(&t.heading, &format!("section type `{n}`"))?;
        }
        for (n, t) in &self.elevation_types {
            heading(&t.heading, &format!("elevation type `{n}`"))?;
        }
        for (n, t) in &self.level_heads {
            heading(&t.heading, &format!("level type `{n}`"))?;
        }
        for (n, t) in &self.spot_elevations {
            heading(&t.heading, &format!("spot elevation type `{n}`"))?;
        }
        if let Some(name) = &self.title_block_name {
            check_text(&format!("{who}: its title block's name"), name, crate::model::MAX_TEXT)?;
            if name.trim().is_empty() {
                return Err(format!("{who}: its title block's name is empty"));
            }
        }
        match (&self.title_block_name, &self.title_block) {
            (Some(name), Some(block)) => block.check(name).map_err(|e| format!("{who}: {e}"))?,
            (Some(name), None) => return Err(format!("{who}: it names a title block `{name}` but holds none")),
            (None, Some(_)) => return Err(format!("{who}: it holds a title block but names none")),
            (None, None) => {}
        }
        Ok(())
    }

    /// The built-in standard it is based on, if any.
    pub fn base_builtin(&self) -> Option<TechnicalStandard> {
        self.base.as_ref().and_then(StandardBase::builtin)
    }

    /// Names the types and families this standard owns after `name`, as a copy of one has them: `<name> – Section`,
    /// `<name> – Elevation`, `<name> – Level Head`, `<name> – Spot Elevation`, `<name> – Standard`,
    /// `<name> – Text 2.5` and `<name> – … Head`. The types keep their settings; only their names change.
    pub fn name_owned_types(&mut self, name: &str) {
        fn renamed<T>(map: &mut BTreeMap<String, T>, from: &str, to: &str) -> bool {
            if from == to || map.contains_key(to) {
                return false;
            }
            match map.remove(from) {
                Some(value) => {
                    map.insert(to.to_string(), value);
                    true
                }
                None => false,
            }
        }
        self.dimension_type_name = Some(format!("{name} – Standard"));
        if self.title_block.is_some() {
            self.title_block_name = Some(format!("{name} – Title Block"));
        }
        if let Some((old, _)) = self.adopted_level_head().map(|(n, t)| (n.clone(), t.clone())) {
            let new = format!("{name} – Level Head");
            if renamed(&mut self.level_heads, &old, &new) {
                self.level_type_name = Some(new);
            }
        }
        if let Some((old, _)) = self.adopted_spot_elevation().map(|(n, t)| (n.clone(), t.clone())) {
            let new = format!("{name} – Spot Elevation");
            if renamed(&mut self.spot_elevations, &old, &new) {
                self.spot_type_name = Some(new);
            }
        }
        if let Some((old, _)) = self.adopted_section_type().map(|(n, t)| (n.clone(), t.clone())) {
            let new = format!("{name} – Section");
            if renamed(&mut self.section_types, &old, &new) {
                self.section_type_name = Some(new);
            }
        }
        if let Some((old, _)) = self.adopted_elevation_type().map(|(n, t)| (n.clone(), t.clone())) {
            let new = format!("{name} – Elevation");
            if renamed(&mut self.elevation_types, &old, &new) {
                self.elevation_type_name = Some(new);
            }
        }
        // Every text type takes the copy's name and its size: `<name> – Text 2.5`. The adopted one stays adopted.
        let adopted_size = self
            .text_type_name
            .as_ref()
            .and_then(|n| self.text_types.get(n))
            .map(|t| t.size)
            .or_else(|| self.text_types.values().next().map(|t| t.size));
        let texts: Vec<(String, crate::text::TextType)> = self.text_types.iter().map(|(n, t)| (n.clone(), t.clone())).collect();
        self.text_types.clear();
        for (_, type_) in texts {
            let new = format!("{name} – Text {:.1}", type_.size);
            self.text_types.insert(new, type_);
        }
        self.text_type_name =
            adopted_size.map(|size| format!("{name} – Text {size:.1}")).or_else(|| self.text_types.keys().next().cloned());
        // The annotation families, and every heading that names one.
        let families: Vec<(String, crate::family::Family)> = self.annotation_families.iter().map(|(n, f)| (n.clone(), f.clone())).collect();
        self.annotation_families.clear();
        let mut renamed_families = BTreeMap::new();
        for (old, family) in families {
            let suffix = old.split_once(" – ").map_or(old.as_str(), |(_, suffix)| suffix);
            let new = format!("{name} – {suffix}");
            renamed_families.insert(old, new.clone());
            self.annotation_families.insert(new, family);
        }
        let rename_heading = |heading: &mut crate::headings::Heading| {
            if let Some(family) = &mut heading.family
                && let Some(new) = renamed_families.get(&family.family)
            {
                family.family = new.clone();
            }
        };
        for t in self.section_types.values_mut() {
            rename_heading(&mut t.heading);
        }
        for t in self.elevation_types.values_mut() {
            rename_heading(&mut t.heading);
        }
        for t in self.level_heads.values_mut() {
            rename_heading(&mut t.heading);
        }
        for t in self.spot_elevations.values_mut() {
            rename_heading(&mut t.heading);
        }
    }
}

/// What a project's own values say otherwise than the standard it follows. Categories and types the standard doesn't name
/// are not compared.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct StandardDiffers {
    pub line_weights: bool,
    pub object_styles: bool,
    pub annotation_types: bool,
    pub section_types: bool,
    pub elevation_types: bool,
    pub text_types: bool,
    pub annotation_families: bool,
}

impl StandardDiffers {
    /// Whether nothing differs.
    pub fn is_empty(self) -> bool {
        !self.line_weights
            && !self.object_styles
            && !self.annotation_types
            && !self.section_types
            && !self.elevation_types
            && !self.text_types
            && !self.annotation_families
    }
}

/// Which standard a project follows: one of the five built in, or one of its own.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum StandardRef {
    /// A built-in preset (NBR, ISO, ANSI, EU, JIS): read-only in a project.
    Builtin(TechnicalStandard),
    /// A standard of the project's, by name.
    Custom(String),
}

impl From<TechnicalStandard> for StandardRef {
    fn from(std: TechnicalStandard) -> StandardRef {
        StandardRef::Builtin(std)
    }
}

impl Serialize for StandardRef {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            StandardRef::Builtin(std) => std.serialize(s),
            StandardRef::Custom(name) => {
                use serde::ser::SerializeMap;
                let mut map = s.serialize_map(Some(1))?;
                map.serialize_entry("custom", name)?;
                map.end()
            }
        }
    }
}

impl<'de> Deserialize<'de> for StandardRef {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<StandardRef, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Raw {
            Code(String),
            Custom { custom: String },
        }
        match Raw::deserialize(d)? {
            Raw::Code(code) => TechnicalStandard::from_code(&code)
                .map(StandardRef::Builtin)
                .ok_or_else(|| serde::de::Error::custom(format!("`{code}` isn't a built-in technical standard"))),
            Raw::Custom { custom } => Ok(StandardRef::Custom(custom)),
        }
    }
}

impl TechnicalStandard {
    /// Its index among [`TechnicalStandard::ALL`].
    fn index(self) -> usize {
        match self {
            TechnicalStandard::Nbr => 0,
            TechnicalStandard::Iso => 1,
            TechnicalStandard::Ansi => 2,
            TechnicalStandard::Eu => 3,
            TechnicalStandard::Jis => 4,
            TechnicalStandard::Ua => 5,
            TechnicalStandard::Vn => 6,
        }
    }

    /// The complete definition of this preset: its line weights, styles, sheets and the types it owns.
    pub fn definition(self) -> &'static StandardDefinition {
        &BUILTIN_DEFINITIONS[self.index()]
    }

    /// The sheet sizes a preset names.
    fn sheet_sizes(self) -> Vec<&'static str> {
        let mut sizes = vec!["A0", "A1", "A2", "A3", "A4"];
        if self == TechnicalStandard::Ansi {
            sizes.extend(["ANSI A", "ANSI B", "ANSI C", "ANSI D", "ANSI E"]);
            sizes.extend(["ARCH A", "ARCH B", "ARCH C", "ARCH D", "ARCH E"]);
        }
        sizes
    }

    /// Builds its definition once for [`TechnicalStandard::definition`].
    fn build_definition(self) -> StandardDefinition {
        use crate::elevation_types::{LevelType, SpotElevationType};
        if self == TechnicalStandard::Ua {
            return ua::definition();
        }
        if self == TechnicalStandard::Vn {
            return vn::definition();
        }
        let units = self.default_units();
        StandardDefinition {
            name: self.name().to_string(),
            base: None,
            region: self.region().to_string(),
            governing_body: self.governing_body().to_string(),
            references: self.reference_standards().iter().map(|r| (*r).to_string()).collect(),
            description: self.description().to_string(),
            projection: self.projection_method(),
            default_units: units,
            sheets: self.sheet_sizes().into_iter().map(|size| (size.to_string(), self.sheet_margins(size))).collect(),
            line_weights: self.line_weights(units),
            object_styles: self.object_styles().into_iter().map(|(c, s)| (c.to_string(), s)).collect(),
            dimension_style: self.dimension_style(),
            dimension_type_name: Some(format!("{} – Standard", self.short_name())),
            dimension_type: Some(self.dimension_style().dimension_type()),
            level_heads: BTreeMap::from([(format!("{} – Level Head", self.short_name()), LevelType::default())]),
            spot_elevations: BTreeMap::from([(format!("{} – Spot Elevation", self.short_name()), SpotElevationType::default())]),
            level_type_name: Some(format!("{} – Level Head", self.short_name())),
            spot_type_name: Some(format!("{} – Spot Elevation", self.short_name())),
            section_types: BTreeMap::new(),
            elevation_types: BTreeMap::new(),
            section_type_name: None,
            elevation_type_name: None,
            text_types: BTreeMap::new(),
            text_type_name: None,
            annotation_families: BTreeMap::new(),
            title_block_name: None,
            title_block: None,
        }
    }
}

/// The built-in definitions, made once: a preset's data never changes.
static BUILTIN_DEFINITIONS: LazyLock<[StandardDefinition; 7]> =
    LazyLock::new(|| std::array::from_fn(|i| TechnicalStandard::ALL[i].build_definition()));

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_in_definitions_pass_their_checks() {
        for std in TechnicalStandard::ALL {
            std.definition().check().unwrap_or_else(|e| panic!("{std:?}: {e}"));
        }
    }

    #[test]
    fn technical_standards_have_codes_and_can_be_parsed() {
        for std in TechnicalStandard::ALL {
            assert_eq!(TechnicalStandard::from_code(std.code()), Some(std));
            assert!(!std.name().is_empty());
            assert!(!std.reference_standards().is_empty());
            assert!(!std.description().is_empty());
        }
        assert_eq!(TechnicalStandard::from_code("abnt"), Some(TechnicalStandard::Nbr));
        assert_eq!(TechnicalStandard::from_code("brasil"), Some(TechnicalStandard::Nbr));
        assert_eq!(TechnicalStandard::from_code("usa"), Some(TechnicalStandard::Ansi));
    }

    #[test]
    fn nbr_sheet_margins_follow_nbr_16752_and_nbr_17067() {
        let a0 = TechnicalStandard::Nbr.sheet_margins("A0");
        assert_eq!(a0.left, 25.0, "NBR 16752 requires 25mm binding margin on all formats");
        assert_eq!(a0.top, 10.0);
        assert_eq!(a0.title_width, 178.0, "NBR 16752 title block max width 178mm");
        assert!(a0.folding_marks, "NBR 17067 folding marks for A0");

        let a3 = TechnicalStandard::Nbr.sheet_margins("A3");
        assert_eq!(a3.left, 25.0);
        assert_eq!(a3.top, 7.0, "NBR 16752 requires 7mm other margins for A2-A4");
        assert_eq!(a3.right, 7.0);
        assert_eq!(a3.bottom, 7.0);
        assert!(a3.folding_marks);

        let a4 = TechnicalStandard::Nbr.sheet_margins("A4");
        assert_eq!(a4.left, 25.0);
        assert_eq!(a4.top, 7.0);
        assert!(!a4.folding_marks, "A4 is the folded target size, no internal folds");
    }

    #[test]
    fn nbr_object_styles_reflect_nbr_6492() {
        let styles = TechnicalStandard::Nbr.object_styles();
        assert_eq!(styles["wall"].cut, Pen(10), "Walls cut are heavy (0.50mm) in NBR 6492");
        assert_eq!(styles["column"].cut, Pen(12), "Structural columns cut are heavier (0.70mm) in NBR 6492");
        assert_eq!(styles["door"].cut, Pen(7), "Doors cut are medium (0.35mm)");
    }
}
