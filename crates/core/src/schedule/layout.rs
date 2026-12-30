//! Which way a schedule reads: its headings over its columns, or down one side of it, each element a column of its own and
//! every text upright. The sheet lays it out in `sheet/aside.rs`. The window's grid and its files keep a row for each element, which is
//! what they are typed in and read back by.

use serde::{Deserialize, Serialize};

/// Where a schedule's headings stand.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    #[default]
    Top,
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Layout {
    #[serde(default)]
    pub headings: Side,
    /// With the headings at a side: each element's column on paper, mm; fitted to what it says without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column_mm: Option<f64>,
}

impl Layout {
    pub fn is_default(&self) -> bool {
        *self == Layout::default()
    }

    /// What is wrong with it, if anything.
    pub(super) fn check(&self) -> Result<(), String> {
        match self.column_mm {
            Some(w) if !(w.is_finite() && (1.0..=2000.0).contains(&w)) => {
                Err(format!("`layout`: `column_mm` is an element's column, 1 to 2000 mm, not {w}"))
            }
            Some(_) if self.headings == Side::Top => Err("`layout`: `column_mm` is for headings at the left or right; with them at the \
                                                          top each field has its own `width_mm`"
                .into()),
            _ => Ok(()),
        }
    }
}
