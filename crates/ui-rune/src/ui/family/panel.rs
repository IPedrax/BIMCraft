//! The document's panel. Slice 1 lists what the family is (its name, category, how many forms, symbols, parameters and types, its
//! file); slice 4 replaces it with the Properties rows of the selection and the Forms and Symbols browser.

use rune::tok::{Theme, type_};
use rune::{El, col, row, text};

use crate::family::FamilyDoc;
use crate::family::category::label;
use crate::lang::t;

pub fn panel(doc: &FamilyDoc, th: &Theme) -> El {
    let family = doc.family();
    let count = |n: Option<usize>| n.map_or_else(String::new, |n| n.to_string());
    let rows: [(&str, &str, String); 8] = [
        ("name", "Name", doc.name()),
        ("category", "Family Category", family.map(|f| t(label(f.category)).to_string()).unwrap_or_default()),
        ("forms", "Forms", count(family.map(|f| f.forms.len()))),
        ("symbols", "Symbols", count(family.map(|f| f.symbols.len()))),
        ("parameters", "Parameters", count(family.map(|f| f.parameters.len()))),
        ("types", "Types", count(family.map(|f| f.types.len()))),
        ("selected", "Selected", doc.selection.len().to_string()),
        ("file", "File", doc.path.as_ref().map(|p| p.display().to_string()).unwrap_or_default()),
    ];
    let mut panel = col().key("family-panel").w(crate::ui::PANEL_WIDTH).h_full().fill(th.card).padding(12.0).gap(8.0);
    for (key, name, value) in rows {
        panel = panel.child(
            row()
                .key(format!("family-{key}"))
                .w_full()
                .gap(8.0)
                .child(text(t(name).to_string()).font(type_::LABEL).color(th.text_secondary))
                .child(text(value).key(format!("family-{key}-value")).font(type_::LABEL).color(th.text).truncate()),
        );
    }
    panel
}
