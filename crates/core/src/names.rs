//! What names what: the one list of every name the model holds of a library entry (a material, a profile family, a type, a
//! pattern…), each with who holds it. Renames, deletes, Purge Unused, the Asset Manager's Used by, Insert from File and project
//! files all read it, so a name it hands out is followed everywhere, and one left out is missed everywhere.
//!
//! What a type names it says itself, beside its fields: its `names_mut` takes it apart in full, with no `..`, so a field added
//! to it doesn't compile until its author says there whether it is a name. A new category of type is one line in
//! [`types_names`], and a new list of the project's one in [`Model::names_mut`], for the same reason. What an element names is
//! in `Element::names_mut` (library.rs). `tests/library_names.rs` holds each kind of holder to all of it.

use std::collections::BTreeMap;

use crate::family::Family;
use crate::ids::Id;
use crate::library::{Kind, family_and_type, graphics_refs, option_ref, rekey_names, rules_refs, schedule_style_refs};
use crate::model::{ColumnType, Element, Model, OpeningType, Types};
use crate::phasing::Status;

/// How a project file holds a name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Written {
    /// As the entry's GUID.
    Guid,
    /// As it is. These joined the list after files were written with them, and a version from before can't read a GUID there. A
    /// reader takes either (`Model::names_from_file`), so whoever next raises `FORMAT` may make them all [`Written::Guid`], with
    /// no step in `Model::migrate`.
    Name,
    /// As its GUID, by a step of its own (`Model::rekey_family_params`): an element's value of its family's parameter.
    ByOwner,
}

/// Which part of its holder a name is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// Its layer, counted from 0.
    Layer(usize),
    /// Any other, by a word: `material`, `profile`; empty where there's no more to say.
    Is(&'static str),
}

/// A name's place on what holds it: which part, and how a file holds it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot {
    pub part: Part,
    pub written: Written,
}

impl Slot {
    pub(crate) const PLAIN: Slot = Slot::on("");
    pub(crate) const MATERIAL: Slot = Slot::on("material");

    pub(crate) const fn on(part: &'static str) -> Slot {
        Slot { part: Part::Is(part), written: Written::Guid }
    }

    /// One a file holds as it is ([`Written::Name`]).
    pub(crate) const fn by_name(part: &'static str) -> Slot {
        Slot { part: Part::Is(part), written: Written::Name }
    }
}

/// Who holds a name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Holder<'a> {
    Element(Id),
    /// An entry of the library: a type, a family, a material…; a group's type for its members.
    Entry(&'a Kind, &'a str),
    /// A named schedule style.
    ScheduleStyle(&'a str),
    /// How a phase's status is drawn.
    Phase(Status),
    /// A category's object style.
    ObjectStyle(&'a str),
    /// The project itself, by which setting.
    Project(&'static str),
}

/// What a struct's `names_mut` gives each name it holds: its place, what it names and the name, which may be put another way.
pub(crate) type Sink<'a> = dyn FnMut(Slot, &Kind, &mut String) + 'a;

/// What the walk gives each name: who holds it, its place there, what it names and the name.
pub type Visit<'a> = dyn FnMut(&Holder, Slot, &Kind, &mut String) + 'a;

/// Material `name`, unless there is none.
pub(crate) fn material(name: &mut String, slot: Slot, f: &mut Sink) {
    if !name.is_empty() {
        f(slot, &Kind::Material, name);
    }
}

/// The materials of `layers`, held in a file as `written`.
pub(crate) fn layers(layers: &mut [crate::model::Layer], written: Written, f: &mut Sink) {
    for (i, l) in layers.iter_mut().enumerate() {
        let crate::model::Layer { id: _, guid: _, function: _, material: name, thickness: _, variable: _, framed: _, demolished: _ } = l;
        material(name, Slot { part: Part::Layer(i), written }, f);
    }
}

/// Type `name` of `category`, unless there is none.
pub(crate) fn type_of(category: &str, name: &mut Option<String>, slot: Slot, f: &mut Sink) {
    if let Some(name) = name.as_mut().filter(|n| !n.is_empty()) {
        f(slot, &Kind::Type(category.into()), name);
    }
}

/// A profile family and its type.
pub(crate) fn profile(family: &mut String, type_name: &mut String, f: &mut Sink) {
    family_and_type(family, type_name, &mut |k, n| f(Slot::on("profile"), k, n));
}

/// The walk over the entries: all of them, or the one asked about.
struct Walk<'a, 'f> {
    only: Option<(&'a Kind, &'a str)>,
    f: &'a mut Visit<'f>,
}

impl Walk<'_, '_> {
    /// Whether entries of `kind` are walked at all: asked before what's shared is taken to change.
    fn wants(&self, is: impl Fn(&Kind) -> bool) -> bool {
        self.only.is_none_or(|(k, _)| is(k))
    }

    /// The names each entry of `kind`, in `map`, holds, as `names` gives them.
    fn each<T>(&mut self, kind: Kind, map: &mut BTreeMap<String, T>, names: impl Fn(&mut T, &mut Sink)) {
        let f = &mut *self.f;
        let mut one = |name: &str, x: &mut T| names(x, &mut |slot, k, n| f(&Holder::Entry(&kind, name), slot, k, n));
        match self.only {
            None => map.iter_mut().for_each(|(name, x)| one(name, x)),
            Some((k, name)) if *k == kind => {
                if let Some(x) = map.get_mut(name) {
                    one(name, x);
                }
            }
            Some(_) => {}
        }
    }

    /// [`Walk::each`], by a `names` that says only what each name is of.
    fn plain<T>(&mut self, kind: Kind, map: &mut BTreeMap<String, T>, names: impl Fn(&mut T, &mut dyn FnMut(&Kind, &mut String))) {
        self.each(kind, map, |x, f| names(x, &mut |k, n| f(Slot::PLAIN, k, n)));
    }

    /// The names the project itself holds in `setting`.
    fn project(&mut self, setting: &'static str, names: impl FnOnce(&mut dyn FnMut(&Kind, &mut String))) {
        if self.only.is_none() {
            names(&mut |k, n| (self.f)(&Holder::Project(setting), Slot::PLAIN, k, n));
        }
    }
}

/// What the project's types name. A new category of type goes here.
fn types_names(types: &mut Types, w: &mut Walk) {
    let Types {
        wall,
        floor,
        door,
        window,
        column,
        roof,
        ceiling,
        railing,
        toposolid,
        room,
        stair,
        ramp,
        structural_column,
        footing,
        runs,
        curtain_panel,
        mullion,
        corner_mullion,
        fascia,
        framing,
        framing_system,
        soffit,
        gutter,
        downspout,
        sheet,
    } = types;
    let of = |category: &str| Kind::Type(category.into());
    w.each(of("wall"), wall, |x, f| x.names_mut(f));
    w.each(of("floor"), floor, |x, f| x.names_mut(f));
    w.each(of("roof"), roof, |x, f| x.names_mut(f));
    w.each(of("ceiling"), ceiling, |x, f| x.names_mut(f));
    w.each(of("toposolid"), toposolid, |x, f| x.names_mut(f));
    for (category, types) in runs {
        w.each(of(category), types, |x, f| x.names_mut(f));
    }
    w.each(of("curtainpanel"), curtain_panel, |x, f| x.names_mut(f));
    w.each(of("mullion"), mullion, |x, f| x.names_mut(f));
    w.each(of("cornermullion"), corner_mullion, |x, f| x.names_mut(f));
    w.each(of("fascia"), fascia, |x, f| x.names_mut(f));
    w.each(of("stair"), stair, |x, f| x.names_mut(f));
    w.each(of("ramp"), ramp, |x, f| x.names_mut(f));
    w.each(of("railing"), railing, |x, f| x.names_mut(f));
    w.each(of("room"), room, |x, f| x.names_mut(f));
    w.each(of("framing"), framing, |x, f| x.names_mut(f));
    w.each(of("framingsystem"), framing_system, |x, f| x.names_mut(f));
    w.each(of("soffit"), soffit, |x, f| x.names_mut(f));
    w.each(of("gutter"), gutter, |x, f| {
        let crate::gutter::GutterType { profile: family, profile_type, material: name } = x;
        profile(family, profile_type, f);
        material(name, Slot::MATERIAL, f);
    });
    w.each(of("downspout"), downspout, |x, f| {
        let crate::downspout::DownspoutType { round: _, width: _, depth: _, material: name } = x;
        material(name, Slot::MATERIAL, f);
    });
    // A sheet type's title block is a type of a title block family.
    w.each(of("sheet"), sheet, |x, f| {
        let crate::model::SheetType { title_block } = x;
        if let Some(b) = title_block {
            family_and_type(&mut b.family, &mut b.type_name, &mut |k, n| f(Slot::on("title_block"), k, n));
        }
    });
    // A door's, a window's and a column's sizes name nothing.
    for x in door.values_mut().chain(window.values_mut()) {
        let OpeningType { width: _, height: _, sill: _, operation: _ } = x;
    }
    for x in column.values_mut().chain(structural_column.values_mut()).chain(footing.values_mut()) {
        let ColumnType { width: _, depth: _, round: _, profile: _ } = x;
    }
}

impl Model {
    /// Every name the model holds of a library entry, given to `f` with who holds it and what it names, which may put another
    /// in its place.
    pub fn names_mut(&mut self, f: &mut Visit) {
        self.walk_names(&mut Walk { only: None, f });
    }

    /// What the entry `name` of `kind` names, and nothing else: what it takes along to another project.
    pub fn entry_names_mut(&mut self, kind: &Kind, name: &str, f: &mut dyn FnMut(&Kind, &mut String)) {
        // Hardscape types are floor types.
        let floor = Kind::Type("floor".into());
        let kind = if matches!(kind, Kind::Type(c) if c == "hardscape") { &floor } else { kind };
        self.walk_names(&mut Walk { only: Some((kind, name)), f: &mut |_, _, k, n| f(k, n) });
    }

    /// Each name the model holds of a library entry, given to `f` with what it names, which may put another in its place:
    /// [`Model::names_mut`] without who holds it.
    pub fn lib_refs_mut(&mut self, f: &mut dyn FnMut(&Kind, &mut String)) {
        self.names_mut(&mut |_, _, k, n| f(k, n));
    }

    fn walk_names(&mut self, w: &mut Walk) {
        // Taken apart in full: a new field says here whether it holds names, or it doesn't compile.
        let Model {
            types,
            materials,
            families,
            parameters,
            classification,
            view_filters,
            view_templates,
            schedule_styles,
            phase_overrides,
            option_sets,
            standard,
            standards,
            line_styles,
            region_types,
            spot_elevation_types,
            level_types,
            section_types,
            elevation_types,
            grid_types,
            detail_groups,
            model_groups,
            title_blocks: _,
            publish_sets,
            distribution_systems,
            coordinates,
            elements,
            viewport_types,
            tag_types,
            tag_defaults,
            area_types,
            object_styles,
            browser,
            // What names no entry of the library.
            format: _,
            name: _,
            uid: _,
            units: _,
            decimals: _,
            signs: _,
            rounding: _,
            display: _,
            language: _,
            room_area: _,
            room_area_default: _,
            halftone: _,
            next_id: _,
            images: _,
            pdfs: _,
            clouds: _,
            cads: _,
            dictionaries: _,
            parameter_map: _,
            phases: _,
            phase_filters: _,
            line_weights: _,
            adopt_dimension_types: _,
            codes: _,
            building_code: _,
            stair_rules: _,
            building_codes: _,
            line_patterns: _,
            fill_patterns: _,
            text_types: _,
            dimension_types: _,
            spot_coordinate_types: _,
            title_values: _,
            reinforcement: _,
            print_sets: _,
            starting_view: _,
            plant_databases: _,
            voltages: _,
            wire_types: _,
            georeference: _,
            spatial_guids: _,
            subcategories: _,
            area_sets: _,
            key_tables: _,
            schedule_snapshots: _,
            browser_schemes: _,
            routing_settings: _,
            pinned: _,
            demand_factors: _,
            library: _,
            loaded: _,
            derived: _,
            code_cache: _,
        } = self;
        if w.only.is_none() {
            for (id, e) in elements.iter_mut() {
                e.names_mut(&mut |slot, k, n| (w.f)(&Holder::Element(*id), slot, k, n));
                let slot = Slot { part: Part::Is("parameter"), written: Written::ByOwner };
                own_materials(e, families, &mut |n| (w.f)(&Holder::Element(*id), slot, &Kind::Material, n));
                let slot = Slot::by_name("parameter");
                own_pictures(e, families, &mut |n| (w.f)(&Holder::Element(*id), slot, &Kind::Picture, n));
            }
        }
        if w.wants(|k| matches!(k, Kind::Type(_))) {
            types_names(types, w);
        }
        if w.wants(|k| *k == Kind::Family) {
            w.each(Kind::Family, families, |x, f| {
                x.material_refs_mut(&mut |n| f(Slot::PLAIN, &Kind::Material, n));
                // The pictures its image parameters' values name, its nested families' too.
                x.image_refs_mut(&mut |id| f(Slot::PLAIN, &Kind::Picture, id));
            });
        }
        if w.wants(|k| *k == Kind::Material) {
            w.plain(Kind::Material, materials, |x, f| {
                x.pictures_mut().filter(|t| !t.image.is_empty()).for_each(|t| f(&Kind::Picture, &mut t.image));
                x.fills_mut().for_each(|p| f(&Kind::FillPattern, p));
            });
        }
        w.plain(Kind::FilledRegionType, region_types, |x, f| {
            [&mut x.foreground, &mut x.background].into_iter().flatten().for_each(|p| f(&Kind::FillPattern, p))
        });
        w.plain(Kind::LineStyle, line_styles, |x, f| x.pattern.iter_mut().for_each(|p| f(&Kind::LinePattern, p)));
        let family = |heading: &mut crate::headings::Heading, f: &mut dyn FnMut(&Kind, &mut String)| {
            if let Some(h) = &mut heading.family {
                f(&Kind::Family, &mut h.family);
            }
        };
        w.plain(Kind::GridType, grid_types, |x, f| {
            family(&mut x.heading, f);
            x.line_pattern.iter_mut().for_each(|p| f(&Kind::LinePattern, p));
        });
        w.plain(Kind::SectionType, section_types, |x, f| {
            family(&mut x.heading, f);
            [&mut x.start_family, &mut x.end_family].into_iter().flatten().for_each(|h| f(&Kind::Family, &mut h.family));
        });
        w.plain(Kind::ElevationType, elevation_types, |x, f| family(&mut x.heading, f));
        w.plain(Kind::LevelType, level_types, |x, f| family(&mut x.heading, f));
        w.plain(Kind::SpotElevationType, spot_elevation_types, |x, f| family(&mut x.heading, f));
        w.plain(Kind::ViewTemplate, view_templates, |x, f| graphics_refs(&mut x.graphics, f));
        for (kind, groups) in [(Kind::DetailGroup, detail_groups), (Kind::ModelGroup, model_groups)] {
            w.each(kind, groups, |x, f| {
                for m in &mut x.members {
                    m.element.names_mut(f);
                    own_pictures(&mut m.element, families, &mut |n| f(Slot::by_name("parameter"), &Kind::Picture, n));
                }
            });
        }
        if w.only.is_none() {
            for (name, x) in schedule_styles.iter_mut() {
                schedule_style_refs(x, &mut |k, n| (w.f)(&Holder::ScheduleStyle(name), Slot::PLAIN, k, n));
            }
            for (status, o) in phase_overrides.iter_mut() {
                o.patterns_mut().for_each(|p| (w.f)(&Holder::Phase(*status), Slot::PLAIN, &Kind::FillPattern, p));
            }
        }
        w.plain(Kind::ViewFilter, view_filters, |x, f| rules_refs(&mut [], &mut x.rules, f));
        w.plain(Kind::Parameter, parameters, |x, f| {
            x.dictionary.iter_mut().for_each(|d| f(&Kind::Dictionary, d));
            x.table.iter_mut().for_each(|t| f(&Kind::KeyTable, t));
            x.type_values.values_mut().filter_map(crate::photos::id_mut).for_each(|id| f(&Kind::Picture, id));
        });
        w.plain(Kind::PublishSet, publish_sets, |x, f| {
            let entries = x.folders.iter_mut().flat_map(|x| &mut x.entries);
            entries.for_each(|e| f(&Kind::PrintSet, &mut e.print_set));
        });
        w.plain(Kind::DistributionSystem, distribution_systems, |x, f| x.voltages_mut().for_each(|v| f(&Kind::Voltage, v)));
        w.plain(Kind::Standard, standards, standard_names);
        w.plain(Kind::ViewportType, viewport_types, |x, f| {
            x.title_family.iter_mut().for_each(|h| f(&Kind::Family, &mut h.family));
        });
        w.plain(Kind::TagType, tag_types, |x, f| {
            x.parts.iter_mut().for_each(|p| f(&Kind::Parameter, &mut p.parameter));
            x.parts.iter_mut().filter_map(|p| p.text_type.as_mut()).chain(x.text_type.as_mut()).for_each(|t| f(&Kind::TextType, t));
        });
        w.plain(Kind::AreaType, area_types, |x, f| f(&Kind::AreaSet, &mut x.set));
        w.project("tag defaults", |f| tag_defaults.values_mut().for_each(|n| f(&Kind::TagType, n)));
        if w.only.is_none() {
            for (category, style) in object_styles.iter_mut() {
                if let Some(p) = style.pattern.as_mut() {
                    (w.f)(&Holder::ObjectStyle(category), Slot::PLAIN, &Kind::LinePattern, p);
                }
            }
        }
        w.project("project browser", |f| {
            for tree in crate::browser::Tree::ALL {
                if let Some(scheme) = browser.branch_mut(tree).scheme.as_mut() {
                    f(&Kind::BrowserScheme, scheme);
                }
            }
        });
        w.project("classification", |f| classification.lib_refs_mut(f));
        w.project("location", |f| f(&Kind::Location, &mut coordinates.active));
        w.project("standard", |f| {
            if let Some(crate::standards::StandardRef::Custom(name)) = standard {
                f(&Kind::Standard, name);
            }
        });
        // A set's primary is an option of its own, which it isn't used by, only led by.
        w.project("design options", |f| {
            for (set, s) in option_sets.iter_mut() {
                s.primary = option_ref(set, &s.primary, f);
            }
        });
    }
}

/// What a standard's own definition names.
fn standard_names(definition: &mut crate::standards::StandardDefinition, f: &mut dyn FnMut(&Kind, &mut String)) {
    if let Some(custom) = definition.base.as_mut().and_then(|base| base.custom.as_mut()) {
        f(&Kind::Standard, custom);
    }
    rekey_names(&mut definition.level_heads, &Kind::LevelType, f);
    rekey_names(&mut definition.spot_elevations, &Kind::SpotElevationType, f);
    rekey_names(&mut definition.section_types, &Kind::SectionType, f);
    rekey_names(&mut definition.elevation_types, &Kind::ElevationType, f);
    rekey_names(&mut definition.text_types, &Kind::TextType, f);
    rekey_names(&mut definition.annotation_families, &Kind::Family, f);
    let headings = (definition.section_types.values_mut().map(|t| &mut t.heading))
        .chain(definition.elevation_types.values_mut().map(|t| &mut t.heading))
        .chain(definition.level_heads.values_mut().map(|t| &mut t.heading))
        .chain(definition.spot_elevations.values_mut().map(|t| &mut t.heading));
    for family in headings.filter_map(|h| h.family.as_mut()) {
        f(&Kind::Family, &mut family.family);
    }
}

/// The materials `e` holds as its own values of its family's material parameters, its family being one of `families`.
pub(crate) fn own_materials(e: &mut Element, families: &BTreeMap<String, Family>, f: &mut dyn FnMut(&mut String)) {
    let Some(family) = e.family().and_then(|(family, _)| families.get(family)) else { return };
    for (_, v) in e.params_mut().into_iter().flatten().filter(|(k, _)| family.material_parameter(k)) {
        if let serde_json::Value::String(name) = v
            && !name.is_empty()
        {
            f(name);
        }
    }
}

/// The pictures `e` holds as its own values of its family's image parameters, its family being one of `families`.
pub(crate) fn own_pictures(e: &mut Element, families: &BTreeMap<String, Family>, f: &mut dyn FnMut(&mut String)) {
    let Some(family) = e.family().and_then(|(family, _)| families.get(family)) else { return };
    let image = |k: &str| family.parameters.iter().any(|p| p.kind == crate::family::Kind::Image && p.name == k);
    for (_, v) in e.params_mut().into_iter().flatten().filter(|(k, _)| image(k)) {
        if let serde_json::Value::String(picture) = v
            && !picture.is_empty()
        {
            f(picture);
        }
    }
}
