//! Schedules' tables: CSV (`schedule::to_csv`), and a spreadsheet of one sheet as Excel's (`schedule::to_xlsx`) or
//! OpenDocument's (`schedule::to_ods`).

use super::super::{Content, Ctx, Family, Format, InTable, Options, Out, Prepared, Takes};
use crate::schedule::{FileUnits, Table};

/// The one table a table format writes, the units it is written in, and its name.
fn table(items: &[Prepared]) -> Result<(&Table, &FileUnits, &InTable, &str), String> {
    match items {
        [item] => match &item.content {
            Content::Table(t, units, photos) => Ok((t, units, photos, item.title.as_str())),
            _ => Err(format!("{} has no table to write", item.title)),
        },
        _ => Err("a table file holds one schedule".to_string()),
    }
}

pub struct Csv;

impl Format for Csv {
    fn id(&self) -> &'static str {
        "csv"
    }
    fn label(&self) -> &'static str {
        "CSV"
    }
    fn extension(&self) -> &'static str {
        "csv"
    }
    fn family(&self) -> Family {
        Family::Schedule
    }
    fn takes(&self) -> &'static [Takes] {
        &[Takes::Table]
    }
    fn write(&self, items: &[Prepared], _: &Options, _: &Ctx) -> Result<Vec<Out>, String> {
        let (t, units, ..) = table(items)?;
        Ok(vec![Out { suffix: None, bytes: crate::schedule::to_csv(t, units).into_bytes() }])
    }
}

pub struct Xlsx;

impl Format for Xlsx {
    fn id(&self) -> &'static str {
        "xlsx"
    }
    fn label(&self) -> &'static str {
        "XLSX"
    }
    fn extension(&self) -> &'static str {
        "xlsx"
    }
    fn family(&self) -> Family {
        Family::Schedule
    }
    fn takes(&self) -> &'static [Takes] {
        &[Takes::Table]
    }
    fn write(&self, items: &[Prepared], _: &Options, _: &Ctx) -> Result<Vec<Out>, String> {
        let (t, units, photos, name) = table(items)?;
        Ok(vec![Out { suffix: None, bytes: crate::schedule::to_xlsx(t, name, units, photos) }])
    }
}

pub struct Ods;

impl Format for Ods {
    fn id(&self) -> &'static str {
        "ods"
    }
    fn label(&self) -> &'static str {
        "ODS"
    }
    fn extension(&self) -> &'static str {
        "ods"
    }
    fn family(&self) -> Family {
        Family::Schedule
    }
    fn takes(&self) -> &'static [Takes] {
        &[Takes::Table]
    }
    fn write(&self, items: &[Prepared], _: &Options, _: &Ctx) -> Result<Vec<Out>, String> {
        let (t, units, _, name) = table(items)?;
        Ok(vec![Out { suffix: None, bytes: crate::schedule::to_ods(t, name, units) }])
    }
}
