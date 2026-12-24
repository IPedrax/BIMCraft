//! A length's field, the same everywhere: shown and typed in the project's units, read on Enter or when it is left and never
//! key by key, and a value left as it is shown kept whole, whatever its text rounds. [`model`] is a building's length, feet and
//! inches where the project has them; [`paper`] a length on a sheet (a text's height, a tick), in inches or millimetres;
//! [`tidy`] what a field that keeps its text as typed does once it is left.

use std::cell::Cell;
use std::ops::RangeInclusive;

use bimcraft_core::units::Units;
use egui::{DragValue, Response};

thread_local! {
    static UNITS: Cell<Units> = const { Cell::new(Units::Millimetres) };
}

/// Each frame's fields follow the open project's units.
pub(crate) fn follow(units: Units) {
    UNITS.with(|u| u.set(units));
}

/// The units the fields are in.
pub(crate) fn units() -> Units {
    UNITS.with(Cell::get)
}

const INCH: f64 = 25.4;

/// A length of the building, mm.
pub(crate) fn model(v: &mut f64, range: RangeInclusive<f64>) -> DragValue<'_> {
    let u = units();
    let per = if u.imperial() { INCH / 8.0 } else { 1.0 };
    field(v, range, per, move |x| u.field(x), move |s| read(s, u)).speed(if u.imperial() { 1.0 } else { 5.0 })
}

/// A length typed; a metric one with a decimal comma too (`0,5`), but not where the comma may part thousands.
fn read(text: &str, units: Units) -> Option<f64> {
    units.parse(text).or_else(|| {
        let (whole, part) = text.trim().split_once(',')?;
        let digits = part.chars().take_while(char::is_ascii_digit).count();
        (!units.imperial() && digits != 3).then(|| units.parse(&format!("{whole}.{part}")))?
    })
}

/// A length on paper, mm.
pub(crate) fn paper(v: &mut f64, range: RangeInclusive<f64>) -> DragValue<'_> {
    let u = units();
    let per = if u.imperial() { INCH / 64.0 } else { 1.0 };
    field(v, range, per, move |x| u.paper(x), move |s| u.parse_paper(s)).speed(if u.imperial() { 0.2 } else { 0.1 })
}

/// `v` dragged in steps of `per` mm, shown by `show` and typed by `read`.
fn field(
    v: &mut f64,
    range: RangeInclusive<f64>,
    per: f64,
    show: impl Fn(f64) -> String + 'static,
    read: impl Fn(&str) -> Option<f64> + 'static,
) -> DragValue<'_> {
    let was = *v;
    let shown = show(was);
    let range = range.start() / per..=range.end() / per;
    // What it holds comes back as it was, not through the steps, so a field looked at and left changes nothing.
    let held = was / per;
    DragValue::from_get_set(move |new| {
        if let Some(x) = new {
            *v = if x == held { was } else { x * per };
        }
        *v / per
    })
    .range(range)
    .custom_formatter(move |x, _| show(x * per))
    .custom_parser(move |s| if s.trim() == shown { Some(held) } else { read(s).map(|mm| mm / per) })
    .max_decimals(if per == 1.0 { 2 } else { 0 })
    .update_while_editing(false)
}

/// Field `r`, which keeps `text` as typed: once it is left (and not while it is typed in), the text is written as the project
/// writes a length, so a bare `6` says what it was read as. One that wouldn't read back as the same length stays as typed.
pub(crate) fn tidy(r: Response, text: &mut String, units: Units) -> Response {
    if !r.has_focus()
        && let Some(mm) = units.parse(text)
    {
        let shown = units.field(mm);
        if units.parse(&shown) == Some(mm) && shown != *text {
            *text = shown;
        }
    }
    r
}
