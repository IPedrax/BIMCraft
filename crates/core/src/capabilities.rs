//! The capability index: questions a person or an agent asks in words, the commands that answer them and the docs that
//! explain them. `capabilities` returns these rows; `docs/capabilities.md` is checked against them by a test.

use serde_json::{Value, json};

pub struct Capability {
    pub topic: &'static str,
    pub question: &'static str,
    pub commands: &'static [&'static str],
    pub docs: &'static [&'static str],
}

pub static ALL: &[Capability] = &[
    Capability {
        topic: "profile",
        question: "How do I cut a non-rectangular hole or shape a wall, such as a triangular gable with a glazed fronton?",
        commands: &["edit_profile", "opening", "glazing", "modify"],
        docs: &["docs/areas/levels-walls-roofs.md"],
    },
    Capability {
        topic: "glazing",
        question: "How do I glaze a triangular gable or another arbitrary outline with a curtain wall?",
        commands: &["glazing", "edit_profile", "wall", "curtain_part", "curtain_grid", "curtain_segment", "curtain_panel_wall", "type"],
        docs: &["docs/areas/curtain-walls.md", "docs/areas/levels-walls-roofs.md"],
    },
    Capability {
        topic: "opening",
        question: "How do I cut a triangular or other non-rectangular opening in a wall, floor or roof?",
        commands: &["opening", "edit_profile", "shaft", "door", "window", "edit_boundary"],
        docs: &["docs/areas/levels-walls-roofs.md"],
    },
    Capability {
        topic: "shape-editing",
        question: "How do I slope a flat floor or roof to drains, add points or split lines, or reset its shape?",
        commands: &["edit_shape", "add_point", "add_split_line", "reset_shape", "falls"],
        docs: &["docs/shape-editing.md", "docs/areas/levels-walls-roofs.md"],
    },
    Capability {
        topic: "curtain-walls",
        question: "How do I edit curtain wall panels, mullions, grids and segments?",
        commands: &[
            "curtain_part",
            "curtain_grid",
            "curtain_segment",
            "curtain_parts",
            "curtain_panel_wall",
            "curtain_panel_restore",
            "glazing",
        ],
        docs: &["docs/areas/curtain-walls.md"],
    },
    Capability {
        topic: "adaptive-families",
        question: "How do I place and move adaptive components by their points?",
        commands: &["adaptive_capture", "adaptive_place", "adaptive_move", "adaptive_evaluate", "family"],
        docs: &["docs/areas/adaptive-families.md"],
    },
    Capability {
        topic: "walls",
        question: "How do I draw walls, doors and windows, join them, and run sweeps and reveals along a wall?",
        commands: &[
            "wall",
            "door",
            "window",
            "flip",
            "pick_new_host",
            "wall_length",
            "cut_geometry",
            "uncut_geometry",
            "join_geometry",
            "switch_join_order",
            "unjoin_geometry",
            "wall_sweep",
            "wall_sweep_set",
            "wall_sweep_extent",
            "wall_sweep_returns",
            "wall_sweep_remove",
            "wall_reveal",
            "wall_reveal_set",
            "wall_reveal_remove",
            "wall_composition",
        ],
        docs: &["docs/areas/levels-walls-roofs.md", "docs/areas/families.md"],
    },
    Capability {
        topic: "floors-and-ceilings",
        question: "How do I make floors, ceilings and shafts from a boundary or a sketch, and change their outline?",
        commands: &[
            "floor",
            "floor_composition",
            "ceiling",
            "ceiling_composition",
            "sketch",
            "shaft",
            "close_shaft",
            "edit_boundary",
            "room_finish",
        ],
        docs: &["docs/areas/levels-walls-roofs.md"],
    },
    Capability {
        topic: "parts",
        question: "How do I take a wall, floor, ceiling or roof apart into its layers, and measure and schedule each one?",
        commands: &["create_parts", "part", "parts", "schedule"],
        docs: &["docs/areas/parts.md", "docs/areas/schedules.md"],
    },
    Capability {
        topic: "roofs",
        question: "How do I make a roof with its soffits, fascias, gutters and dormers?",
        commands: &[
            "roof",
            "dormer",
            "dormer_cut",
            "soffit",
            "fascia",
            "fascia_modify",
            "fascia_remove",
            "fascia_starters",
            "gutter",
            "gutter_modify",
            "gutter_remove",
            "gutter_starters",
            "downspout",
            "falls",
        ],
        docs: &["docs/areas/levels-walls-roofs.md"],
    },
    Capability {
        topic: "stairs",
        question: "How do I make stairs, ramps and railings, and check a stair against the building code?",
        commands: &[
            "stair",
            "stair_sketch",
            "stair_opening",
            "stair_solve",
            "stair_check",
            "stair_dimensions",
            "guard_check",
            "stair_storeys",
            "stair_numbers",
            "stair_display",
            "ramp",
            "railing",
            "railing_hosts",
            "railing_junction",
            "railing_part",
        ],
        docs: &["docs/areas/levels-walls-roofs.md", "docs/areas/building-codes.md"],
    },
    Capability {
        topic: "levels-and-grids",
        question: "How do I set up levels, grids, reference planes, work planes and scope boxes?",
        commands: &[
            "level",
            "change_level",
            "grid",
            "grid_type",
            "reference_plane",
            "work_plane",
            "edit_work_plane",
            "scope_box",
            "scope_box_edge",
        ],
        docs: &["docs/areas/levels-walls-roofs.md", "docs/areas/scope-boxes.md"],
    },
    Capability {
        topic: "masses",
        question: "How do I model a mass and make walls, floors and roofs from its faces?",
        commands: &["mass", "mass_floors", "wall_by_face", "floor_by_face", "roof_by_face", "update_by_face", "show_mass"],
        docs: &["docs/areas/massing.md"],
    },
    Capability {
        topic: "rooms-and-areas",
        question: "How do I place rooms, measure areas and make area plans?",
        commands: &[
            "room",
            "room_add",
            "room_unplace",
            "room_separator",
            "room_area",
            "area",
            "area_line",
            "area_type",
            "area_set",
            "area_plan",
            "area_check",
        ],
        docs: &["docs/areas/area-plans.md"],
    },
    Capability {
        topic: "site",
        question: "How do I model the ground, paths, terraces, excavations and the property's boundary?",
        commands: &[
            "toposolid",
            "toposurface",
            "toposurface_from_cloud",
            "toposurface_from_heights",
            "toposolid_from_toposurface",
            "toposolid_import",
            "simplify_toposolid",
            "split_toposolid",
            "floor_from_toposolid",
            "shape_by_topography",
            "interpolate_point",
            "grade",
            "graded_region",
            "excavate",
            "terrace",
            "retaining_wall",
            "path",
            "path_curb",
            "curb",
            "hardscape",
            "subdivide",
            "contours",
            "flat_contours",
            "label_contours",
            "ground_at",
            "cut_fill",
            "property_line",
            "site_check",
        ],
        docs: &["docs/areas/site.md", "docs/areas/property-boundaries.md"],
    },
    Capability {
        topic: "terrain-water",
        question: "How do I analyse a terrain's slopes and where its rain runs?",
        commands: &["terrain_analysis", "flow", "catchments", "drainage_check"],
        docs: &["docs/areas/site.md"],
    },
    Capability {
        topic: "planting",
        question: "How do I place plants, hedges, creepers and planting areas from a plant database?",
        commands: &[
            "plant",
            "planting_area",
            "plant_search",
            "plant_database",
            "plant_database_import",
            "plant_database_export",
            "scatter",
            "hedge",
            "creeper",
            "number",
        ],
        docs: &["docs/areas/planting.md"],
    },
    Capability {
        topic: "surroundings",
        question: "How do I bring in OpenStreetMap's buildings, elevation data or a LandXML survey?",
        commands: &[
            "fetch_osm",
            "import_osm",
            "building_shell",
            "osm_floor_plans",
            "fetch_elevation",
            "landxml_import",
            "landxml_info",
            "landxml_export",
            "georeference",
        ],
        docs: &["docs/areas/osm-import.md", "docs/areas/geofetch.md", "docs/areas/landxml.md"],
    },
    Capability {
        topic: "structure",
        question: "How do I model columns, beams, footings and framing?",
        commands: &[
            "column",
            "structural_column",
            "beam",
            "member_composition",
            "footing",
            "strip_footing",
            "frame",
            "framing",
            "framing_system",
            "framing_members",
            "framing_member",
            "unframe",
            "timber_framing",
            "truss",
            "truss_split",
            "column_schedule",
            "load_points",
        ],
        docs: &["docs/areas/structure-and-mep.md"],
    },
    Capability {
        topic: "reinforcement",
        question: "How do I reinforce a beam, a column, a slab or a footing, and check its bars against a concrete code?",
        commands: &["reinforce", "rebar", "reinforcement_preset", "rebar_detail", "steel_list", "cut_plan"],
        docs: &["docs/areas/structure-and-mep.md", "docs/areas/rebar-detail.md"],
    },
    Capability {
        topic: "piping-and-ducts",
        question: "How do I draw pipes and ducts and size water, drains, vents, storm drains and hydrants?",
        commands: &[
            "pipe",
            "duct",
            "network",
            "water_size",
            "reservoir_size",
            "drain_size",
            "vent_size",
            "storm_size",
            "hydrant_size",
            "carrier_fill",
        ],
        docs: &["docs/areas/structure-and-mep.md"],
    },
    Capability {
        topic: "hangers",
        question: "How do I hang ducts, pipes, trays and units from the structure over them, and find what nothing holds?",
        commands: &["hanger"],
        docs: &["docs/areas/hvac.md"],
    },
    Capability {
        topic: "routing",
        question: "How do I route pipes, ducts, cable trays and conduits, with their fittings, connectors and slopes?",
        commands: &["fittings", "fitting", "cap_open_ends", "connect", "route", "generate_layout", "slope", "routing_settings"],
        docs: &["docs/areas/routing.md"],
    },
    Capability {
        topic: "irrigation",
        question: "How do I lay out irrigation: pipes, sprinklers, valves, zones, and their sizes and run times?",
        commands: &["irrigation_pipe", "sprinkler", "valve", "irrigation_check", "irrigation_schedule", "irrigation_size", "coverage"],
        docs: &["docs/areas/irrigation.md"],
    },
    Capability {
        topic: "electrical",
        question: "How do I draw wiring, set up boards and circuits, and check their protection and demand?",
        commands: &[
            "conduit",
            "cable_tray",
            "wire",
            "cabling",
            "down_conductor",
            "ground_conductor",
            "panel",
            "panel_schedule",
            "circuit",
            "conduit_fill",
            "voltage",
            "distribution_system",
            "wire_type",
            "demand",
            "demand_factors",
            "building_demand",
            "dr_check",
            "dps_check",
            "bath_volumes",
        ],
        docs: &["docs/areas/structure-and-mep.md"],
    },
    Capability {
        topic: "building-codes",
        question: "How do I choose the building codes a project follows, read their rules and check the model?",
        commands: &[
            "building_code",
            "building_code_import",
            "building_code_export",
            "code_rules",
            "code_check",
            "site_climate",
            "steel_library",
        ],
        docs: &["docs/areas/building-codes.md"],
    },
    Capability {
        topic: "families",
        question: "How do I load, make and place families, by hand or by code?",
        commands: &[
            "family",
            "family_library",
            "type_catalog",
            "starters",
            "component",
            "symbol_set",
            "model_by_code",
            "import_mesh",
            "reload_mesh",
            "family_parameter_add",
            "family_parameter_transfer",
            "favorite",
            "annotation",
            "detail_component",
            "component_boundary",
            "component_grid",
        ],
        docs: &["docs/areas/families.md", "docs/areas/family-library.md", "docs/areas/starter-library.md", "docs/areas/model-by-code.md"],
    },
    Capability {
        topic: "types-and-names",
        question: "How do I change, rename, delete or purge types, and find what uses one?",
        commands: &[
            "type",
            "rename_type",
            "delete_type",
            "rename",
            "purge",
            "library",
            "assets",
            "import_assets",
            "export_assets",
            "delete_assets",
        ],
        docs: &["docs/areas/assets.md", "docs/areas/families.md"],
    },
    Capability {
        topic: "materials",
        question: "How do I set materials, colours and paint?",
        commands: &["material", "material_priorities", "materials_used", "standard_color", "paint", "align_material"],
        docs: &["docs/areas/materials.md", "docs/areas/material-priorities.md"],
    },
    Capability {
        topic: "parameters",
        question: "How do I add project parameters, set many values at once and exchange them as a table or a CSV file?",
        commands: &[
            "parameter",
            "parameter_list",
            "parameter_batch",
            "parameter_import",
            "parameter_values_import",
            "parameter_export",
            "parameter_merge",
            "parameter_purge",
            "type_parameter",
            "shared_parameters",
            "dictionary",
            "dictionary_mount",
        ],
        docs: &["docs/areas/parameters.md"],
    },
    Capability {
        topic: "classification",
        question: "How do I classify elements by a table such as a national one?",
        commands: &[
            "classification_systems",
            "classification_table",
            "classification_parameters",
            "classify",
            "classification_brief",
            "classification_answer",
            "classification_check",
        ],
        docs: &["docs/areas/classification.md"],
    },
    Capability {
        topic: "schedules",
        question: "How do I make schedules, takeoffs and key tables, edit their cells and exchange them with a spreadsheet?",
        commands: &[
            "schedule",
            "schedule_edit",
            "schedule_export",
            "schedule_import",
            "schedule_check",
            "schedule_snapshot",
            "schedule_compare",
            "takeoff",
            "quantities",
            "refresh_takeoff",
            "key_table",
            "schedule_style",
            "key_table_import",
            "key_table_export",
            "table",
            "graphic_schedule",
            "legend",
            "graphic_legend",
            "note_block",
            "refresh_table",
        ],
        docs: &["docs/areas/schedules.md", "docs/areas/quantities.md"],
    },
    Capability {
        topic: "tags-and-keynotes",
        question: "How do I tag elements and note them with keynotes?",
        commands: &["tag", "tag_type", "tag_check", "tag_arrange", "keynote", "keynotes", "keynote_source", "keynote_edit", "keynote_sync"],
        docs: &["docs/areas/annotation-families.md"],
    },
    Capability {
        topic: "dimensions",
        question: "How do I dimension a drawing, hold a dimension and note heights, slopes and coordinates?",
        commands: &[
            "dimension",
            "dimension_3d",
            "dimension_type",
            "dimension_text",
            "dimension_segment",
            "dimension_value",
            "dimension_constraint",
            "measure",
            "spot",
            "spot_elevation_type",
            "spot_slope",
            "spot_coordinate",
            "spot_coordinate_type",
            "north_arrow",
            "level_type",
            "level_head",
            "arrange",
            "room_dimension_plan",
            "door_dimension_plan",
            "building_dimension_plan",
        ],
        docs: &["docs/areas/views-and-graphics.md"],
    },
    Capability {
        topic: "text-and-lines",
        question: "How do I write text and draw detail lines, filled regions and patterns?",
        commands: &[
            "text",
            "text_type",
            "find_replace",
            "check_spelling",
            "spelling_words",
            "detail_line",
            "line_style",
            "line_pattern",
            "make_line_pattern",
            "linework",
            "convert_lines",
            "convert_spline",
            "join_polyline",
            "explode",
            "filled_region",
            "filled_region_type",
            "fill_pattern",
            "make_fill_pattern",
            "align_pattern",
            "rotate_pattern",
            "move_pattern",
            "align_material",
            "import_fill_patterns",
            "export_fill_patterns",
        ],
        docs: &["docs/areas/views-and-graphics.md", "docs/areas/detail-items.md"],
    },
    Capability {
        topic: "views",
        question: "How do I make sections, elevations, callouts and 3D views, and set what they show?",
        commands: &[
            "section",
            "section_type",
            "elevation",
            "elevation_type",
            "detail_view",
            "drafting_view",
            "replace_view",
            "duplicate_view",
            "crop",
            "annotation_crop",
            "underlay",
            "scale",
            "detail",
            "visual_style",
            "section_box",
            "orient_to_view",
            "perspective",
            "axonometric",
            "camera",
            "sun",
            "background",
            "graphic_display_options",
            "graphics",
            "object_styles",
            "line_weights",
            "halftone",
            "filter",
            "template",
        ],
        docs: &["docs/areas/views-and-graphics.md"],
    },
    Capability {
        topic: "sheets",
        question: "How do I lay out sheets with their title blocks, views and revisions?",
        commands: &[
            "sheet",
            "title_block",
            "place",
            "viewport_type",
            "revisions",
            "revision",
            "revision_cloud",
            "element_revision",
            "sheet_revisions",
            "revision_move",
            "revision_merge",
            "revision_delete",
            "revision_numbering",
            "revision_system",
            "revision_settings",
            "print_set",
        ],
        docs: &["docs/areas/views-and-graphics.md", "docs/areas/revisions.md"],
    },
    Capability {
        topic: "browser",
        question: "How do I organise the Project Browser and choose the view a project opens with?",
        commands: &["browser_organization", "browser_scheme", "browser_folder", "browser_move", "starting_view"],
        docs: &["docs/areas/desktop.md"],
    },
    Capability {
        topic: "phases-and-options",
        question: "How do I set phases, renovation and design options?",
        commands: &["phase", "phase_filter", "renovation", "option"],
        docs: &["docs/areas/phasing.md"],
    },
    Capability {
        topic: "groups",
        question: "How do I group elements and repeat the group?",
        commands: &[
            "create_group",
            "model_group",
            "detail_group",
            "repeating_detail",
            "group_type",
            "edit_group",
            "ungroup",
            "add_to_group",
            "remove_from_group",
            "exclude_member",
            "restore_excluded",
            "finish_group",
            "cancel_group",
            "resolve_group",
        ],
        docs: &["docs/areas/groups.md"],
    },
    Capability {
        topic: "editing",
        question: "How do I move, copy, array, mirror, trim, split or delete elements?",
        commands: &[
            "modify",
            "move",
            "copy",
            "copy_to_clipboard",
            "cut_to_clipboard",
            "paste",
            "rotate",
            "mirror",
            "scale_elements",
            "align",
            "array",
            "edit_array",
            "offset",
            "corner",
            "trim_extend",
            "split",
            "split_segments",
            "fillet",
            "vertex",
            "match_properties",
            "pin",
            "unpin",
            "delete",
            "undo",
            "redo",
        ],
        docs: &["docs/areas/arrays.md", "docs/areas/copy-paste.md"],
    },
    Capability {
        topic: "finding",
        question: "How do I find elements, read their fields and look at the model?",
        commands: &[
            "elements",
            "inspect",
            "select_by_id",
            "ids_of",
            "select_instances",
            "filter_selection",
            "render",
            "box_hits",
            "schema",
            "capabilities",
        ],
        docs: &["docs/areas/agent-catalog.md", "docs/areas/looking-at-results.md"],
    },
    Capability {
        topic: "luxcore",
        question: "How do I render a view or a material preview with LuxCore, and check its availability or progress?",
        commands: &[
            "luxcore_render",
            "luxcore_render_info",
            "luxcore_materials",
            "luxcore_material_preview",
            "luxcore_render_status",
            "luxcore_render_cancel",
        ],
        docs: &["docs/areas/plugins.md", "docs/areas/materials.md"],
    },
    Capability {
        topic: "files",
        question: "How do I open, save, recover and publish a project, and export it as IFC, PDF, DXF or a picture?",
        commands: &["new", "open", "save", "autosave", "recover", "export", "export_formats", "publish", "publish_set", "insert"],
        docs: &["docs/areas/export.md", "docs/areas/ifc-exchange.md"],
    },
    Capability {
        topic: "links-and-imports",
        question: "How do I link other models and bring in drawings, pictures, PDFs and point clouds?",
        commands: &[
            "link",
            "links",
            "reload",
            "reload_from",
            "unload",
            "import_cad",
            "cad_layers",
            "reload_cad",
            "cad_query",
            "dxf_layers",
            "image",
            "picture",
            "reload_image",
            "pdf_pages",
            "point_cloud",
            "point_cloud_index",
        ],
        docs: &["docs/areas/cad-import.md", "docs/areas/point-clouds.md"],
    },
    Capability {
        topic: "coordination",
        question: "How do I find clashes and exchange issues and reports with other programs?",
        commands: &[
            "clash",
            "clash_export",
            "bcf_read",
            "bcf_view",
            "ifc_survey",
            "export_crosscheck",
            "compare_crosscheck",
            "catalogue_export",
            "catalogue_import",
            "odt_template",
            "odt_set",
        ],
        docs: &["docs/areas/ifc-import.md"],
    },
    Capability {
        topic: "project-settings",
        question: "How do I set a project's information, units, language, coordinates and drawing standard?",
        commands: &[
            "project_info",
            "units",
            "language",
            "coordinates",
            "location",
            "specify_coordinates",
            "rotate_project_north",
            "convert_coordinates",
            "standard",
            "custom_standard",
            "custom_standard_export",
            "custom_standard_import",
        ],
        docs: &["docs/areas/coordinates.md", "docs/areas/views-and-graphics.md"],
    },
    Capability {
        topic: "samples",
        question: "How do I make a sample building to try things on?",
        commands: &["highrise", "tower"],
        docs: &["docs/areas/looking-at-results.md"],
    },
];

fn row_json(c: &Capability) -> Value {
    json!({"topic": c.topic, "question": c.question, "commands": c.commands, "docs": c.docs})
}

/// The rows as JSON, optionally filtered by topic.
pub fn rows_json(topic: Option<&str>) -> Value {
    let picked: Vec<Value> = ALL.iter().filter(|c| topic.is_none_or(|t| c.topic.eq_ignore_ascii_case(t.trim()))).map(row_json).collect();
    Value::Array(picked)
}

pub fn topics() -> Vec<&'static str> {
    ALL.iter().map(|c| c.topic).collect()
}

/// The human-readable index kept at `docs/capabilities.md`; a test compares the file with this text.
pub fn markdown() -> String {
    let mut out = String::from("# Capabilities\n\n");
    out.push_str("The capability index answers \"what can BIMCraft do?\" for questions asked in task words. `capabilities` returns\n");
    out.push_str("the same rows as JSON, and the catalog search (`list_commands`) finds the commands by their keywords, phrases\n");
    out.push_str("and `see_also` links.\n\n");
    for c in ALL {
        out.push_str(&format!("## {}\n\n{}\n\n", c.topic, c.question));
        out.push_str(&format!("- Commands: {}\n", c.commands.iter().map(|x| format!("`{x}`")).collect::<Vec<_>>().join(", ")));
        out.push_str(&format!("- Docs: {}\n\n", c.docs.iter().map(|x| format!("`{x}`")).collect::<Vec<_>>().join(", ")));
    }
    out.push_str("## An example: a glazed triangular gable\n\n");
    out.push_str(
        "1. `list_commands {\"filter\": \"треугольный фронтон\"}` or `{\"filter\": \"glazing\"}` finds `edit_profile` and `glazing`.\n",
    );
    out.push_str(
        "2. `schema {\"category\": \"glazing\"}` lists the curtain wall's fields, including `profile` with the triangular example.\n",
    );
    out.push_str("3. `glazing {\"points\": [[0,0],[8400,0]], \"height\": 2941, \"profile\": [[[0,0],[8400,0],[4200,2941]]]}` makes the\n");
    out.push_str("   glazed gable directly; `edit_profile` sets the same profile on an existing plain or curtain wall, and\n");
    out.push_str("   `opening` cuts a triangular hole with a second loop in the same `profile`.\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn repo() -> &'static Path {
        Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).unwrap_or(Path::new("."))
    }

    #[test]
    fn the_capability_index_names_only_commands_that_exist() {
        for row in ALL {
            for id in row.commands {
                assert!(crate::engine::find(id).is_some(), "capability `{}` names unknown command `{id}`", row.topic);
            }
            for doc in row.docs {
                assert!(repo().join(doc).is_file(), "capability `{}` names missing doc `{doc}`", row.topic);
            }
        }
    }

    /// The index answers "what can it do?", so every command is under some question: a new command joins a row here, or a new one.
    #[test]
    fn every_command_is_in_the_capability_index() {
        let missing: Vec<&str> =
            crate::engine::commands().iter().map(|c| c.id).filter(|id| !ALL.iter().any(|row| row.commands.contains(id))).collect();
        assert!(missing.is_empty(), "no row of capabilities.rs names {missing:?}");
        let mut topics = topics();
        topics.sort_unstable();
        assert!(topics.windows(2).all(|w| w[0] != w[1]), "a topic twice: {topics:?}");
    }

    #[test]
    fn the_profile_capability_row_answers_the_gable_question() {
        let row = ALL.iter().find(|c| c.topic == "profile").expect("profile capability");
        assert!(row.question.to_lowercase().contains("gable") || row.question.contains("фронтон"), "{}", row.question);
        assert!(row.commands.contains(&"edit_profile") && row.commands.contains(&"opening"), "{:?}", row.commands);
    }

    #[test]
    fn the_capability_doc_matches_the_index() {
        let path = repo().join("docs/capabilities.md");
        let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let text = text.replace("\r\n", "\n");
        if std::env::var_os("BIMCRAFT_WRITE_CAPABILITIES").is_some() {
            std::fs::write(&path, markdown()).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            return;
        }
        assert_eq!(text, markdown(), "docs/capabilities.md is out of date with capabilities.rs");
    }
}
