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
use crate::model::{Element, Model, OpeningType, SheetType, TitleBlockType, Types};
use crate::phasing::Status;

/// `name` while it isn't taken; else the next like it that isn't. A name counts on only from one or two digits after a space,
/// `Camera 1` giving `Camera 2`: any other number says something (`Sill 900`, `Kitchen 2024`) and is kept, `Sill 900 2`.
pub(crate) fn next_name(name: &str, taken: &std::collections::BTreeSet<String>) -> String {
    let counts = name.rsplit_once(' ').is_some_and(|(_, n)| (1..=2).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit()));
    if counts || !taken.contains(name) {
        return next_like(name, taken);
    }
    (2u64..).map(|n| format!("{name} {n}")).find(|n| !taken.contains(n)).unwrap_or_default()
}

/// A section's, a callout's or another number while it isn't taken; else the next that isn't: `D-01` gives `D-02`, `A` gives `A 2`.
/// A name goes by [`next_name`].
pub(crate) fn next_like(name: &str, taken: &std::collections::BTreeSet<String>) -> String {
    if !taken.contains(name) {
        return name.to_string();
    }
    let stem = name.trim_end_matches(|c: char| c.is_ascii_digit());
    let digits = name.get(stem.len()..).unwrap_or_default();
    // A long run of digits is somebody's code, and no count.
    let count = digits.parse::<u64>().ok().filter(|_| digits.len() <= 9);
    let (first, wide) = (count.map_or(2, |n| n + 1), digits.len());
    let numbered = |n: u64| if count.is_some() { format!("{stem}{n:0wide$}") } else { format!("{name} {n}") };
    (first..).map(numbered).find(|n| !taken.contains(n)).unwrap_or_default()
}

/// How a project file holds a name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Written {
    /// As the entry's GUID.
    Guid,
    /// As it is. These joined the list after files were written with them, and a version from before can't read a GUID there. A
    /// reader takes either (`Model::names_from_file`), so whoever next raises `FORMAT` may make them all [`Written::Guid`], with
    /// no step in `Model::migrate`.
    Name,
    /// As its GUID, by a step of its own (`Model::rekey_family_params`): an element's, or a group's member's, value of its
    /// family's parameter.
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
    /// A row of Object Styles, by its category or subcategory.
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
        let crate::model::Layer {
            id: _,
            guid: _,
            function: _,
            material: name,
            thickness: _,
            variable: _,
            framed: _,
            demolished: _,
            new: _,
        } = l;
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
        soffit,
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
        gutter,
        downspout,
        creeper,
        connection,
        framing,
        framing_system,
        truss,
        sheet,
    } = types;
    let of = |category: &str| Kind::Type(category.into());
    w.each(of("wall"), wall, |x, f| x.names_mut(f));
    w.each(of("floor"), floor, |x, f| x.names_mut(f));
    w.each(of("roof"), roof, |x, f| x.names_mut(f));
    w.each(of("ceiling"), ceiling, |x, f| x.names_mut(f));
    w.each(of("toposolid"), toposolid, |x, f| x.names_mut(f));
    w.each(of("soffit"), soffit, |x, f| x.names_mut(f));
    for (category, types) in [("column", column), ("structuralcolumn", structural_column), ("footing", footing)] {
        w.each(of(category), types, |x, f| {
            x.names_mut(f);
        });
    }
    for (category, types) in runs {
        w.each(of(category), types, |x, f| x.names_mut(f));
    }
    w.each(of("curtainpanel"), curtain_panel, |x, f| x.names_mut(f));
    w.each(of("mullion"), mullion, |x, f| x.names_mut(f));
    w.each(of("cornermullion"), corner_mullion, |x, f| x.names_mut(f));
    w.each(of("fascia"), fascia, |x, f| x.names_mut(f));
    w.each(of("gutter"), gutter, |x, f| x.names_mut(f));
    w.each(of("downspout"), downspout, |x, f| x.names_mut(f));
    w.each(of("creeper"), creeper, |x, f| x.names_mut(f));
    w.each(of("connection"), connection, |x, f| x.names_mut(f));
    w.each(of("stair"), stair, |x, f| x.names_mut(f));
    w.each(of("ramp"), ramp, |x, f| x.names_mut(f));
    w.each(of("railing"), railing, |x, f| x.names_mut(f));
    w.each(of("room"), room, |x, f| x.names_mut(f));
    w.each(of("framing"), framing, |x, f| x.names_mut(f));
    w.each(of("framingsystem"), framing_system, |x, f| x.names_mut(f));
    w.each(of("truss"), truss, |x, f| x.names_mut(f));
    w.each(of("sheet"), sheet, |x, f| {
        let SheetType { title_block } = x;
        if let Some(TitleBlockType { family, type_name }) = title_block {
            family_and_type(family, type_name, &mut |k, n| f(Slot::on("title block"), k, n));
        }
    });
    // A door's and a window's sizes name nothing.
    for x in door.values_mut().chain(window.values_mut()) {
        let OpeningType { width: _, height: _, sill: _, operation: _ } = x;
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
            schedule_style: _,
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
            viewport_types,
            tag_types,
            tag_defaults,
            area_types,
            browser,
            revisions,
            revision_system,
            object_styles,
            detail_groups,
            model_groups,
            publish_sets,
            distribution_systems,
            coordinates,
            elements,
            // What names no entry of the library.
            format: _,
            name: _,
            uid: _,
            units: _,
            decimals: _,
            signs: _,
            rounding: _,
            material_priorities: _,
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
            key_tables: _,
            schedule_snapshots: _,
            area_sets: _,
            browser_schemes: _,
            revision_numberings: _,
            revision_systems: _,
            revisions_by_sheet: _,
            cloud_arc: _,
            parameter_map: _,
            phases: _,
            phase_filters: _,
            subcategories: _,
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
            // What a version before title blocks were families held, kept as it was read.
            title_blocks: _,
            title_values: _,
            reinforcement: _,
            print_sets: _,
            starting_view: _,
            spelling_words: _,
            plant_databases: _,
            voltages: _,
            wire_types: _,
            georeference: _,
            spatial_guids: _,
            pinned: _,
            demand_factors: _,
            routing_settings: _,
            library: _,
            loaded: _,
            derived: _,
            code_cache: _,
        } = self;
        if w.only.is_none() {
            for (id, e) in elements.iter_mut() {
                e.names_mut(&mut |slot, k, n| (w.f)(&Holder::Element(*id), slot, k, n));
                let slot = Slot { part: Part::Is("parameter"), written: Written::ByOwner };
                own_values(e, families, &mut |k, n| (w.f)(&Holder::Element(*id), slot, k, n));
            }
        }
        if w.wants(|k| matches!(k, Kind::Type(_))) {
            types_names(types, w);
        }
        if w.wants(|k| *k == Kind::Family) {
            w.each(Kind::Family, families, |x, f| {
                x.material_refs_mut(&mut |n| f(Slot::PLAIN, &Kind::Material, n));
                x.image_refs_mut(&mut |n| f(Slot::PLAIN, &Kind::Picture, n));
                // What it is drawn in, its symbols' and a nested family's: the project's of that name.
                x.style_refs_mut(&mut |k, n| f(Slot::by_name("symbol"), k, n));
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
        w.each(Kind::GridType, grid_types, |x, f| {
            heading_family(&mut x.heading.family, HEADING, f);
            x.line_pattern.iter_mut().for_each(|p| f(Slot::PLAIN, &Kind::LinePattern, p));
        });
        w.each(Kind::SectionType, section_types, |x, f| {
            heading_family(&mut x.heading.family, HEADING, f);
            heading_family(&mut x.start_family, "start family", f);
            heading_family(&mut x.end_family, "end family", f);
        });
        w.each(Kind::ElevationType, elevation_types, |x, f| heading_family(&mut x.heading.family, HEADING, f));
        w.each(Kind::LevelType, level_types, |x, f| heading_family(&mut x.heading.family, HEADING, f));
        w.each(Kind::SpotElevationType, spot_elevation_types, |x, f| heading_family(&mut x.heading.family, HEADING, f));
        w.each(Kind::ViewportType, viewport_types, |x, f| heading_family(&mut x.title_family, "title family", f));
        w.each(Kind::TagType, tag_types, |x, f| {
            for p in &mut x.parts {
                f(Slot::PLAIN, &Kind::Parameter, &mut p.parameter);
                p.text_type.iter_mut().for_each(|t| f(Slot::PLAIN, &Kind::TextType, t));
            }
            x.text_type.iter_mut().for_each(|t| f(Slot::PLAIN, &Kind::TextType, t));
            heading_family(&mut x.family, "tag family", f);
        });
        w.plain(Kind::AreaType, area_types, |x, f| f(&Kind::AreaSet, &mut x.set));
        w.plain(Kind::ViewTemplate, view_templates, |x, f| graphics_refs(&mut x.graphics, f));
        for (kind, groups) in [(Kind::DetailGroup, detail_groups), (Kind::ModelGroup, model_groups)] {
            w.each(kind, groups, |x, f| {
                for m in &mut x.members {
                    m.element.names_mut(f);
                    let slot = Slot { part: Part::Is("parameter"), written: Written::ByOwner };
                    own_values(&mut m.element, families, &mut |k, n| f(slot, k, n));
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
            for (category, x) in object_styles.iter_mut() {
                x.pattern.iter_mut().for_each(|p| (w.f)(&Holder::ObjectStyle(category), Slot::PLAIN, &Kind::LinePattern, p));
            }
        }
        w.plain(Kind::ViewFilter, view_filters, |x, f| rules_refs(&mut [], &mut x.rules, f));
        w.plain(Kind::Parameter, parameters, |x, f| {
            x.dictionary.iter_mut().for_each(|d| f(&Kind::Dictionary, d));
            x.table.iter_mut().for_each(|t| f(&Kind::KeyTable, t));
            // The pictures it gives types.
            x.type_values.values_mut().filter_map(crate::photos::id_mut).for_each(|id| f(&Kind::Picture, id));
        });
        w.plain(Kind::PublishSet, publish_sets, |x, f| {
            let entries = x.folders.iter_mut().flat_map(|x| &mut x.entries);
            entries.for_each(|e| f(&Kind::PrintSet, &mut e.print_set));
        });
        w.plain(Kind::DistributionSystem, distribution_systems, |x, f| x.voltages_mut().for_each(|v| f(&Kind::Voltage, v)));
        w.each(Kind::Standard, standards, standard_names);
        w.project("classification", |f| classification.lib_refs_mut(f));
        w.project("tag types", |f| tag_defaults.values_mut().for_each(|t| f(&Kind::TagType, t)));
        w.project("project browser", |f| {
            for tree in crate::browser::Tree::ALL {
                browser.branch_mut(tree).scheme.iter_mut().for_each(|s| f(&Kind::BrowserScheme, s));
            }
        });
        w.project("revisions", |f| {
            for r in revisions.iter_mut() {
                r.numbering.iter_mut().for_each(|n| f(&Kind::RevisionNumbering, n));
                f(&Kind::RevisionSystem, &mut r.system);
            }
            f(&Kind::RevisionSystem, revision_system);
        });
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

/// The part of a type its heading's family is on.
const HEADING: &str = "heading family";

/// The annotation family a head, a mark or a viewport's title is drawn with, and its type, which files hold as it is: `part` is
/// which of them.
fn heading_family(heading: &mut Option<crate::headings::HeadingFamily>, part: &'static str, f: &mut Sink) {
    let Some(h) = heading else { return };
    if let Some(t) = &mut h.type_name {
        let mut full = format!("{}: {t}", h.family);
        f(Slot::by_name(part), &Kind::FamilyType, &mut full);
        if let Some(now) = full.strip_prefix(&format!("{}: ", h.family)) {
            *t = now.to_string();
        }
    }
    f(Slot::on(part), &Kind::Family, &mut h.family);
}

/// What a standard's own definition names.
fn standard_names(definition: &mut crate::standards::StandardDefinition, f: &mut Sink) {
    if let Some(custom) = definition.base.as_mut().and_then(|base| base.custom.as_mut()) {
        f(Slot::on("base"), &Kind::Standard, custom);
    }
    rekey_names(&mut definition.level_heads, &Kind::LevelType, &mut |k, n| f(Slot::on("level type"), k, n));
    rekey_names(&mut definition.spot_elevations, &Kind::SpotElevationType, &mut |k, n| f(Slot::on("spot elevation type"), k, n));
    rekey_names(&mut definition.section_types, &Kind::SectionType, &mut |k, n| f(Slot::on("section type"), k, n));
    rekey_names(&mut definition.elevation_types, &Kind::ElevationType, &mut |k, n| f(Slot::on("elevation type"), k, n));
    rekey_names(&mut definition.text_types, &Kind::TextType, &mut |k, n| f(Slot::on("text type"), k, n));
    rekey_names(&mut definition.annotation_families, &Kind::Family, &mut |k, n| f(Slot::on("annotation family"), k, n));
    let headings = (definition.section_types.values_mut().map(|t| ("section type's heading family", &mut t.heading)))
        .chain(definition.elevation_types.values_mut().map(|t| ("elevation type's heading family", &mut t.heading)))
        .chain(definition.level_heads.values_mut().map(|t| ("level type's heading family", &mut t.heading)))
        .chain(definition.spot_elevations.values_mut().map(|t| ("spot elevation type's heading family", &mut t.heading)));
    for (part, heading) in headings {
        if let Some(family) = heading.family.as_mut() {
            f(Slot::on(part), &Kind::Family, &mut family.family);
        }
    }
}

/// The materials and pictures `e` holds as its own values of its family's parameters, its family being one of `families`.
pub(crate) fn own_values(e: &mut Element, families: &BTreeMap<String, Family>, f: &mut dyn FnMut(&Kind, &mut String)) {
    let Some(family) = e.family().and_then(|(family, _)| families.get(family)) else { return };
    for (k, v) in e.params_mut().into_iter().flatten() {
        let kind = match family.parameters.iter().find(|p| p.name == *k).map(|p| p.kind) {
            Some(crate::family::Kind::Material) => Kind::Material,
            Some(crate::family::Kind::Image) => Kind::Picture,
            _ => continue,
        };
        if let serde_json::Value::String(name) = v
            && !name.is_empty()
        {
            f(&kind, name);
        }
    }
}
