//! The document's right-hand column and its ribbon (slice 4). The column is Revit's Properties palette for what the document has selected
//! (`family::props`: a heading, then groups of rows, each folding under its header), the family's browser (its forms, symbols, connectors
//! and components, one row each) and, at its foot, a summary of what the family is (its name, how many forms, symbols, parameters and
//! types, how many things are selected, its file). The ribbon is the tabs of `family::ribbon`, one row of tabs over the active tab's
//! panels. `associate.rs` is Associate Family Parameter, the dialog a row's "=" opens. A handler only calls a method of `App`
//! (`app/family/props.rs`, `ribbon.rs`); what an edit becomes is a `family` command on the draft.

use rune::tok::{Theme, type_};
use rune::{El, ScrollSpec, col, row, text};
use rune_kit::{Collapsible, Kit};

use crate::app::App;
use crate::family::FamilyDoc;
use crate::family::category::label;
use crate::family::props::Group;
use crate::lang::t;

mod associate;
mod browser;
mod rows;
mod tabs;

#[cfg(test)]
mod tests;

pub use associate::layers;

/// How tall the browser grows before it scrolls, points.
const BROWSER: f32 = 220.0;

/// The ribbon: the tabs, and the panels of the one shown.
pub fn ribbon(s: &App, doc: &FamilyDoc, th: &Theme, kit: &Kit, layer: &mut Vec<El>) -> El {
    tabs::bar(s, doc, th, kit, layer)
}

/// The column: Properties, the browser and the summary.
pub fn panel(s: &App, doc: &FamilyDoc, th: &Theme) -> El {
    if !doc.ribbon.properties {
        return col().key("family-panel-hidden").w(0.0).h_full();
    }
    let kit = Kit::neutral(s.dark());
    let props = &doc.props;
    let mut body = col().key("family-properties").w_full().gap(8.0);
    if !props.panel.heading.is_empty() {
        body = body.child(text(props.panel.heading.clone()).key("family-heading").font(type_::TITLE).color(th.text).truncate());
    }
    body =
        body.children(props.refusal.as_ref().map(|why| text(why.clone()).key("family-refusal").font(type_::LABEL).color(th.text).wrap()));
    body = body.child(col().key("family-rows").w_full().gap(6.0).children(props.panel.groups.iter().map(|g| group(doc, g, th, &kit))));
    body = body.children(props.panel.notes.iter().map(|n| text(n.clone()).font(type_::LABEL).color(th.text_secondary).wrap()));
    col()
        .key("family-panel")
        .w(crate::ui::PANEL_WIDTH)
        .h_full()
        .fill(th.card)
        .padding(12.0)
        .gap(8.0)
        .child(body.scroll(ScrollSpec::default()).grow(1.0).min_h(0.0))
        .child(browser::browser(doc, th).max_h(BROWSER).scroll(ScrollSpec::default()))
        .child(summary(doc, th))
}

/// A group of rows under a header that folds it.
fn group(doc: &FamilyDoc, g: &Group, th: &Theme, kit: &Kit) -> El {
    let key = g.key.clone();
    let open = !doc.props.folded.contains(&g.key);
    let mut c = Collapsible::new(g.name.clone(), open).on_toggle(move |s: &mut App| s.family_prop_fold(&key));
    if open {
        c = c.child(col().w_full().gap(4.0).children(g.rows.iter().map(|r| rows::row_of(doc, r, th, kit))));
    }
    c.build(kit)
}

/// What the family is, at the foot of the column: its name, category and how many forms, symbols, parameters and types it has, how many
/// things are selected, and its file.
fn summary(doc: &FamilyDoc, th: &Theme) -> El {
    let family = doc.family();
    let count = |n: Option<usize>| n.map_or_else(String::new, |n| n.to_string());
    let lines: [(&str, &str, String); 8] = [
        ("name", "Name", doc.name()),
        ("category", "Family Category", family.map(|f| t(label(f.category)).to_string()).unwrap_or_default()),
        ("forms", "Forms", count(family.map(|f| f.forms.len()))),
        ("symbols", "Symbols", count(family.map(|f| f.symbols.len()))),
        ("parameters", "Parameters", count(family.map(|f| f.parameters.len()))),
        ("types", "Types", count(family.map(|f| f.types.len()))),
        ("selected", "Selected", doc.selection.len().to_string()),
        ("file", "File", doc.path.as_ref().map(|p| p.display().to_string()).unwrap_or_default()),
    ];
    let mut summary = col().key("family-summary").w_full().gap(2.0);
    for (key, name, value) in lines {
        summary = summary.child(
            row()
                .key(format!("family-{key}"))
                .w_full()
                .gap(8.0)
                .child(text(t(name).to_string()).font(type_::LABEL).color(th.text_secondary))
                .child(text(value).key(format!("family-{key}-value")).font(type_::LABEL).color(th.text).truncate()),
        );
    }
    summary
}
