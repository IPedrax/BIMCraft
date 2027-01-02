//! The categories a family may be of, in the order New Family offers them, and their English names (egui's `category_label`): the
//! words go through `lang::t` where they are drawn.

use bimcraft_core::family::Category;

pub const CATEGORIES: [Category; 29] = [
    Category::Furniture,
    Category::Casework,
    Category::Plumbing,
    Category::Drain,
    Category::PipeFitting,
    Category::PipeAccessory,
    Category::Equipment,
    Category::Outlet,
    Category::Switch,
    Category::AirTerminal,
    Category::Earthing,
    Category::InspectionBox,
    Category::DataOutlet,
    Category::VoiceOutlet,
    Category::PatchPanel,
    Category::Rack,
    Category::StructuralColumn,
    Category::Beam,
    Category::Mechanical,
    Category::Hanger,
    Category::Specialty,
    Category::AudioVisual,
    Category::FireProtection,
    Category::FireAlarm,
    Category::Entourage,
    Category::Lighting,
    Category::Generic,
    Category::Door,
    Category::Window,
];

/// The category's name, in English.
pub fn label(c: Category) -> &'static str {
    match c {
        Category::Furniture => "Furniture",
        Category::Casework => "Casework",
        Category::Plumbing => "Plumbing Fixtures",
        Category::Drain => "Drains",
        Category::PipeFitting => "Pipe Fittings",
        Category::PipeAccessory => "Pipe Accessories",
        Category::DuctFitting => "Duct Fittings",
        Category::Hanger => "Hangers",
        Category::DuctAccessory => "Duct Accessories",
        Category::CableTrayFitting => "Cable Tray Fittings",
        Category::ConduitFitting => "Conduit Fittings",
        // Not offered yet: Rune has no irrigation tools.
        Category::IrrigationSprinkler => "Irrigation Sprinklers",
        Category::IrrigationValve => "Irrigation Valves",
        Category::Equipment => "Electrical Equipment",
        Category::Outlet => "Outlets",
        Category::Switch => "Switches",
        Category::AirTerminal => "Air Terminals",
        Category::Earthing => "Earthing Electrodes",
        Category::InspectionBox => "Inspection Boxes",
        Category::DataOutlet => "Data Outlets",
        Category::VoiceOutlet => "Voice Outlets",
        Category::PatchPanel => "Patch Panels",
        Category::Rack => "Racks",
        // Not offered in New Family yet: Rune has no planting tools.
        Category::Planting => "Planting",
        Category::Site => "Site",
        // Not offered yet: Rune's Column tool places the project's own types only.
        Category::Column => "Columns",
        Category::StructuralColumn => "Structural Columns",
        Category::Beam => "Beams",
        Category::Mechanical => "Mechanical Equipment",
        Category::Specialty => "Specialty Equipment",
        Category::AudioVisual => "Audio Visual Devices",
        Category::FireProtection => "Fire Protection",
        Category::FireAlarm => "Fire Alarm Devices",
        Category::Entourage => "Entourage",
        Category::Lighting => "Lighting",
        Category::Generic => "Generic",
        Category::Door => "Door",
        Category::Window => "Window",
        // Not offered in New Family: Rune has no editor for paper symbols yet (#600 drew it in egui).
        Category::Annotation => "Generic Annotation",
        // Not offered either: a title block is a paper family too.
        Category::TitleBlock => "Title Block",
        // Not offered either: a profile is drawn as sketch lines, which Rune's family editor doesn't edit yet.
        Category::Profile => "Profile",
        // Nor a truss family, whose webs are drawn as lines too.
        Category::Truss => "Truss",
        Category::Baluster => "Balusters and Newels",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_category_is_offered_once_with_a_name() {
        for (i, c) in CATEGORIES.iter().enumerate() {
            assert!(!label(*c).is_empty());
            assert!(!CATEGORIES[..i].contains(c), "{c:?} twice");
        }
        assert_eq!(CATEGORIES.len(), 29);
    }
}
