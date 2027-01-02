# Capabilities

The capability index answers "what can BIMCraft do?" for questions asked in task words. `capabilities` returns
the same rows as JSON, and the catalog search (`list_commands`) finds the commands by their keywords, phrases
and `see_also` links.

## profile

How do I cut a non-rectangular hole or shape a wall, such as a triangular gable with a glazed fronton?

- Commands: `edit_profile`, `opening`, `glazing`, `modify`
- Docs: `docs/areas/levels-walls-roofs.md`

## glazing

How do I glaze a triangular gable or another arbitrary outline with a curtain wall?

- Commands: `glazing`, `edit_profile`, `wall`, `curtain_part`, `curtain_grid`, `curtain_segment`, `curtain_panel_wall`, `type`
- Docs: `docs/areas/curtain-walls.md`, `docs/areas/levels-walls-roofs.md`

## opening

How do I cut a triangular or other non-rectangular opening in a wall, floor or roof?

- Commands: `opening`, `edit_profile`, `shaft`, `door`, `window`, `edit_boundary`
- Docs: `docs/areas/levels-walls-roofs.md`

## shape-editing

How do I slope a flat floor or roof to drains, add points or split lines, or reset its shape?

- Commands: `edit_shape`, `add_point`, `add_split_line`, `reset_shape`, `falls`
- Docs: `docs/shape-editing.md`, `docs/areas/levels-walls-roofs.md`

## curtain-walls

How do I edit curtain wall panels, mullions, grids and segments?

- Commands: `curtain_part`, `curtain_grid`, `curtain_segment`, `curtain_parts`, `curtain_panel_wall`, `curtain_panel_restore`, `glazing`
- Docs: `docs/areas/curtain-walls.md`

## adaptive-families

How do I place and move adaptive components by their points?

- Commands: `adaptive_capture`, `adaptive_place`, `adaptive_move`, `adaptive_evaluate`, `family`
- Docs: `docs/areas/adaptive-families.md`

## walls

How do I draw walls, doors and windows, join them, and run sweeps and reveals along a wall?

- Commands: `wall`, `door`, `window`, `flip`, `pick_new_host`, `wall_length`, `cut_geometry`, `uncut_geometry`, `join_geometry`, `switch_join_order`, `unjoin_geometry`, `wall_sweep`, `wall_sweep_set`, `wall_sweep_extent`, `wall_sweep_returns`, `wall_sweep_remove`, `wall_reveal`, `wall_reveal_set`, `wall_reveal_remove`, `wall_composition`
- Docs: `docs/areas/levels-walls-roofs.md`, `docs/areas/families.md`

## floors-and-ceilings

How do I make floors, ceilings and shafts from a boundary or a sketch, and change their outline?

- Commands: `floor`, `floor_composition`, `ceiling`, `ceiling_composition`, `sketch`, `shaft`, `close_shaft`, `edit_boundary`, `room_finish`
- Docs: `docs/areas/levels-walls-roofs.md`

## parts

How do I take a wall, floor, ceiling or roof apart into its layers, and measure and schedule each one?

- Commands: `create_parts`, `part`, `parts`, `schedule`
- Docs: `docs/areas/parts.md`, `docs/areas/schedules.md`

## roofs

How do I make a roof with its soffits, fascias, gutters and dormers?

- Commands: `roof`, `dormer`, `dormer_cut`, `soffit`, `fascia`, `fascia_modify`, `fascia_remove`, `fascia_starters`, `gutter`, `gutter_modify`, `gutter_remove`, `gutter_starters`, `downspout`, `falls`
- Docs: `docs/areas/levels-walls-roofs.md`

## stairs

How do I make stairs, ramps and railings, and check a stair against the building code?

- Commands: `stair`, `stair_sketch`, `stair_opening`, `stair_solve`, `stair_check`, `stair_dimensions`, `guard_check`, `stair_storeys`, `stair_numbers`, `stair_display`, `ramp`, `railing`, `railing_hosts`, `railing_junction`, `railing_part`
- Docs: `docs/areas/levels-walls-roofs.md`, `docs/areas/building-codes.md`

## levels-and-grids

How do I set up levels, grids, reference planes, work planes and scope boxes?

- Commands: `level`, `change_level`, `grid`, `grid_type`, `reference_plane`, `work_plane`, `edit_work_plane`, `scope_box`, `scope_box_edge`
- Docs: `docs/areas/levels-walls-roofs.md`, `docs/areas/scope-boxes.md`

## masses

How do I model a mass and make walls, floors and roofs from its faces?

- Commands: `mass`, `mass_floors`, `wall_by_face`, `floor_by_face`, `roof_by_face`, `update_by_face`, `show_mass`
- Docs: `docs/areas/massing.md`

## rooms-and-areas

How do I place rooms, measure areas and make area plans?

- Commands: `room`, `room_add`, `room_unplace`, `room_separator`, `room_area`, `area`, `area_line`, `area_type`, `area_set`, `area_plan`, `area_check`
- Docs: `docs/areas/area-plans.md`

## site

How do I model the ground, paths, terraces, excavations and the property's boundary?

- Commands: `toposolid`, `toposurface`, `toposurface_from_cloud`, `toposurface_from_heights`, `toposolid_from_toposurface`, `toposolid_import`, `simplify_toposolid`, `split_toposolid`, `floor_from_toposolid`, `shape_by_topography`, `interpolate_point`, `grade`, `graded_region`, `excavate`, `terrace`, `retaining_wall`, `path`, `path_curb`, `curb`, `hardscape`, `subdivide`, `contours`, `flat_contours`, `label_contours`, `ground_at`, `cut_fill`, `property_line`, `site_check`
- Docs: `docs/areas/site.md`, `docs/areas/property-boundaries.md`

## terrain-water

How do I analyse a terrain's slopes and where its rain runs?

- Commands: `terrain_analysis`, `flow`, `catchments`, `drainage_check`
- Docs: `docs/areas/site.md`

## planting

How do I place plants, hedges, creepers and planting areas from a plant database?

- Commands: `plant`, `planting_area`, `plant_search`, `plant_database`, `plant_database_import`, `plant_database_export`, `scatter`, `hedge`, `creeper`, `number`
- Docs: `docs/areas/planting.md`

## surroundings

How do I bring in OpenStreetMap's buildings, elevation data or a LandXML survey?

- Commands: `fetch_osm`, `import_osm`, `building_shell`, `osm_floor_plans`, `fetch_elevation`, `landxml_import`, `landxml_info`, `landxml_export`, `georeference`
- Docs: `docs/areas/osm-import.md`, `docs/areas/geofetch.md`, `docs/areas/landxml.md`

## structure

How do I model columns, beams, footings and framing?

- Commands: `column`, `structural_column`, `beam`, `member_composition`, `footing`, `strip_footing`, `frame`, `framing`, `framing_system`, `framing_members`, `framing_member`, `unframe`, `timber_framing`, `truss`, `truss_split`, `column_schedule`, `load_points`
- Docs: `docs/areas/structure-and-mep.md`

## reinforcement

How do I reinforce a beam, a column, a slab or a footing, and check its bars against a concrete code?

- Commands: `reinforce`, `rebar`, `reinforcement_preset`, `rebar_detail`, `steel_list`, `cut_plan`
- Docs: `docs/areas/structure-and-mep.md`, `docs/areas/rebar-detail.md`

## piping-and-ducts

How do I draw pipes and ducts and size water, drains, vents, storm drains and hydrants?

- Commands: `pipe`, `duct`, `network`, `water_size`, `reservoir_size`, `drain_size`, `vent_size`, `storm_size`, `hydrant_size`, `carrier_fill`
- Docs: `docs/areas/structure-and-mep.md`

## hangers

How do I hang ducts, pipes, trays and units from the structure over them, and find what nothing holds?

- Commands: `hanger`
- Docs: `docs/areas/hvac.md`

## routing

How do I route pipes, ducts, cable trays and conduits, with their fittings, connectors and slopes?

- Commands: `fittings`, `fitting`, `cap_open_ends`, `connect`, `route`, `generate_layout`, `slope`, `routing_settings`
- Docs: `docs/areas/routing.md`

## irrigation

How do I lay out irrigation: pipes, sprinklers, valves, zones, and their sizes and run times?

- Commands: `irrigation_pipe`, `sprinkler`, `valve`, `irrigation_check`, `irrigation_schedule`, `irrigation_size`, `coverage`
- Docs: `docs/areas/irrigation.md`

## electrical

How do I draw wiring, set up boards and circuits, and check their protection and demand?

- Commands: `conduit`, `cable_tray`, `wire`, `cabling`, `down_conductor`, `ground_conductor`, `panel`, `panel_schedule`, `circuit`, `conduit_fill`, `voltage`, `distribution_system`, `wire_type`, `demand`, `demand_factors`, `building_demand`, `dr_check`, `dps_check`, `bath_volumes`
- Docs: `docs/areas/structure-and-mep.md`

## building-codes

How do I choose the building codes a project follows, read their rules and check the model?

- Commands: `building_code`, `building_code_import`, `building_code_export`, `code_rules`, `code_check`, `site_climate`, `steel_library`
- Docs: `docs/areas/building-codes.md`

## families

How do I load, make and place families, by hand or by code?

- Commands: `family`, `family_library`, `type_catalog`, `starters`, `component`, `symbol_set`, `model_by_code`, `import_mesh`, `reload_mesh`, `family_parameter_add`, `family_parameter_transfer`, `favorite`, `annotation`, `detail_component`, `component_boundary`, `component_grid`
- Docs: `docs/areas/families.md`, `docs/areas/family-library.md`, `docs/areas/starter-library.md`, `docs/areas/model-by-code.md`

## types-and-names

How do I change, rename, delete or purge types, and find what uses one?

- Commands: `type`, `rename_type`, `delete_type`, `rename`, `purge`, `library`, `assets`, `import_assets`, `export_assets`, `delete_assets`
- Docs: `docs/areas/assets.md`, `docs/areas/families.md`

## materials

How do I set materials, colours and paint?

- Commands: `material`, `material_priorities`, `materials_used`, `standard_color`, `paint`, `align_material`
- Docs: `docs/areas/materials.md`, `docs/areas/material-priorities.md`

## parameters

How do I add project parameters, set many values at once and exchange them as a table or a CSV file?

- Commands: `parameter`, `parameter_list`, `parameter_batch`, `parameter_import`, `parameter_values_import`, `parameter_export`, `parameter_merge`, `parameter_purge`, `type_parameter`, `shared_parameters`, `dictionary`, `dictionary_mount`
- Docs: `docs/areas/parameters.md`

## classification

How do I classify elements by a table such as a national one?

- Commands: `classification_systems`, `classification_table`, `classification_parameters`, `classify`, `classification_brief`, `classification_answer`, `classification_check`
- Docs: `docs/areas/classification.md`

## schedules

How do I make schedules, takeoffs and key tables, edit their cells and exchange them with a spreadsheet?

- Commands: `schedule`, `schedule_edit`, `schedule_export`, `schedule_import`, `schedule_check`, `schedule_snapshot`, `schedule_compare`, `takeoff`, `quantities`, `refresh_takeoff`, `key_table`, `schedule_style`, `key_table_import`, `key_table_export`, `table`, `graphic_schedule`, `legend`, `graphic_legend`, `note_block`, `refresh_table`
- Docs: `docs/areas/schedules.md`, `docs/areas/quantities.md`

## tags-and-keynotes

How do I tag elements and note them with keynotes?

- Commands: `tag`, `tag_type`, `tag_check`, `tag_arrange`, `keynote`, `keynotes`, `keynote_source`, `keynote_edit`, `keynote_sync`
- Docs: `docs/areas/annotation-families.md`

## dimensions

How do I dimension a drawing, hold a dimension and note heights, slopes and coordinates?

- Commands: `dimension`, `dimension_3d`, `dimension_type`, `dimension_text`, `dimension_segment`, `dimension_value`, `dimension_constraint`, `measure`, `spot`, `spot_elevation_type`, `spot_slope`, `spot_coordinate`, `spot_coordinate_type`, `north_arrow`, `level_type`, `level_head`, `arrange`, `room_dimension_plan`, `door_dimension_plan`, `building_dimension_plan`
- Docs: `docs/areas/views-and-graphics.md`

## text-and-lines

How do I write text and draw detail lines, filled regions and patterns?

- Commands: `text`, `text_type`, `find_replace`, `check_spelling`, `spelling_words`, `detail_line`, `line_style`, `line_pattern`, `make_line_pattern`, `linework`, `convert_lines`, `convert_spline`, `join_polyline`, `explode`, `filled_region`, `filled_region_type`, `fill_pattern`, `make_fill_pattern`, `align_pattern`, `rotate_pattern`, `move_pattern`, `align_material`, `import_fill_patterns`, `export_fill_patterns`
- Docs: `docs/areas/views-and-graphics.md`, `docs/areas/detail-items.md`

## views

How do I make sections, elevations, callouts and 3D views, and set what they show?

- Commands: `section`, `section_type`, `elevation`, `elevation_type`, `detail_view`, `drafting_view`, `replace_view`, `duplicate_view`, `crop`, `annotation_crop`, `underlay`, `scale`, `detail`, `visual_style`, `section_box`, `orient_to_view`, `perspective`, `axonometric`, `camera`, `sun`, `background`, `graphic_display_options`, `graphics`, `object_styles`, `line_weights`, `halftone`, `filter`, `template`
- Docs: `docs/areas/views-and-graphics.md`

## sheets

How do I lay out sheets with their title blocks, views and revisions?

- Commands: `sheet`, `title_block`, `place`, `viewport_type`, `revisions`, `revision`, `revision_cloud`, `element_revision`, `sheet_revisions`, `revision_move`, `revision_merge`, `revision_delete`, `revision_numbering`, `revision_system`, `revision_settings`, `print_set`
- Docs: `docs/areas/views-and-graphics.md`, `docs/areas/revisions.md`

## browser

How do I organise the Project Browser and choose the view a project opens with?

- Commands: `browser_organization`, `browser_scheme`, `browser_folder`, `browser_move`, `starting_view`
- Docs: `docs/areas/desktop.md`

## phases-and-options

How do I set phases, renovation and design options?

- Commands: `phase`, `phase_filter`, `renovation`, `option`
- Docs: `docs/areas/phasing.md`

## groups

How do I group elements and repeat the group?

- Commands: `create_group`, `model_group`, `detail_group`, `repeating_detail`, `group_type`, `edit_group`, `ungroup`, `add_to_group`, `remove_from_group`, `exclude_member`, `restore_excluded`, `finish_group`, `cancel_group`, `resolve_group`
- Docs: `docs/areas/groups.md`

## editing

How do I move, copy, array, mirror, trim, split or delete elements?

- Commands: `modify`, `move`, `copy`, `copy_to_clipboard`, `cut_to_clipboard`, `paste`, `rotate`, `mirror`, `scale_elements`, `align`, `array`, `edit_array`, `offset`, `corner`, `trim_extend`, `split`, `split_segments`, `fillet`, `vertex`, `match_properties`, `pin`, `unpin`, `delete`, `undo`, `redo`
- Docs: `docs/areas/arrays.md`, `docs/areas/copy-paste.md`

## finding

How do I find elements, read their fields and look at the model?

- Commands: `elements`, `inspect`, `select_by_id`, `ids_of`, `select_instances`, `filter_selection`, `render`, `box_hits`, `schema`, `capabilities`
- Docs: `docs/areas/agent-catalog.md`, `docs/areas/looking-at-results.md`

## luxcore

How do I render a view or a material preview with LuxCore, and check its availability or progress?

- Commands: `luxcore_render`, `luxcore_render_info`, `luxcore_materials`, `luxcore_material_preview`, `luxcore_render_status`, `luxcore_render_cancel`
- Docs: `docs/areas/plugins.md`, `docs/areas/materials.md`

## files

How do I open, save, recover and publish a project, and export it as IFC, PDF, DXF or a picture?

- Commands: `new`, `open`, `save`, `autosave`, `recover`, `export`, `export_formats`, `publish`, `publish_set`, `insert`
- Docs: `docs/areas/export.md`, `docs/areas/ifc-exchange.md`

## links-and-imports

How do I link other models and bring in drawings, pictures, PDFs and point clouds?

- Commands: `link`, `links`, `reload`, `reload_from`, `unload`, `import_cad`, `cad_layers`, `reload_cad`, `cad_query`, `dxf_layers`, `image`, `picture`, `reload_image`, `pdf_pages`, `point_cloud`, `point_cloud_index`
- Docs: `docs/areas/cad-import.md`, `docs/areas/point-clouds.md`

## coordination

How do I find clashes and exchange issues and reports with other programs?

- Commands: `clash`, `clash_export`, `bcf_read`, `bcf_view`, `ifc_survey`, `export_crosscheck`, `compare_crosscheck`, `catalogue_export`, `catalogue_import`, `odt_template`, `odt_set`
- Docs: `docs/areas/ifc-import.md`

## project-settings

How do I set a project's information, units, language, coordinates and drawing standard?

- Commands: `project_info`, `units`, `language`, `coordinates`, `location`, `specify_coordinates`, `rotate_project_north`, `convert_coordinates`, `standard`, `custom_standard`, `custom_standard_export`, `custom_standard_import`
- Docs: `docs/areas/coordinates.md`, `docs/areas/views-and-graphics.md`

## samples

How do I make a sample building to try things on?

- Commands: `highrise`, `tower`
- Docs: `docs/areas/looking-at-results.md`

## An example: a glazed triangular gable

1. `list_commands {"filter": "треугольный фронтон"}` or `{"filter": "glazing"}` finds `edit_profile` and `glazing`.
2. `schema {"category": "glazing"}` lists the curtain wall's fields, including `profile` with the triangular example.
3. `glazing {"points": [[0,0],[8400,0]], "height": 2941, "profile": [[[0,0],[8400,0],[4200,2941]]]}` makes the
   glazed gable directly; `edit_profile` sets the same profile on an existing plain or curtain wall, and
   `opening` cuts a triangular hole with a second loop in the same `profile`.
