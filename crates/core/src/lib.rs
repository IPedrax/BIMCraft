//! BIMCraft core: the building model, the command engine every front end drives, plan views
//! rendered to SVG and PNG, sections, elevations, the 3D view, sheets printed to PDF, schedules
//! and IFC4 export. Nothing here knows about a UI.

pub mod adaptive;
pub mod align;
#[cfg(test)]
mod align_tests;
pub mod alignment;
pub mod annotation_crop;
#[cfg(test)]
mod annotation_crop_tests;
#[cfg(test)]
mod area_speed_tests;
pub mod areas;
pub mod array;
#[cfg(test)]
mod array_tests;
pub mod assets;
#[cfg(test)]
mod assets_tests;
pub mod autosave;
#[cfg(test)]
mod autosave_tests;
#[cfg(test)]
mod axonometric_tests;
pub mod background_grid;
#[cfg(test)]
mod background_tests;
pub mod bath;
mod bcf;
pub mod bima;
pub mod bimc;
pub mod bounds;
pub mod bridge;
pub mod browser;
#[cfg(test)]
mod browser_tests;
pub mod building_demand;
mod building_dims;
#[cfg(test)]
mod building_dims_tests;
pub mod cad;
#[cfg(test)]
mod cad_tests;
#[cfg(test)]
mod camera_view_tests;
pub mod capabilities;
mod carrier_fill;
pub mod catalog;
#[cfg(test)]
mod ceiling_plan_tests;
#[cfg(test)]
mod ceiling_slope_tests;
pub mod ceilings;
pub mod central;
#[cfg(test)]
mod central_tests;
pub mod chain;
#[cfg(test)]
mod circuit_tests;
mod clash;
#[cfg(test)]
mod clash_tests;
pub mod classification;
#[cfg(test)]
mod classification_tests;
pub mod clipboard;
#[cfg(test)]
mod clipboard_tests;
pub mod cloud;
#[cfg(test)]
mod cloud_tests;
pub mod codes;
pub mod column_schedule;
#[cfg(test)]
mod column_schedule_tests;
// Its tests of file sizes stand beside what they test.
#[allow(clippy::items_after_test_module)]
mod commands;
#[cfg(test)]
mod component_dims_tests;
mod component_geometry;
#[cfg(test)]
mod component_paint_plan_tests;
#[cfg(test)]
mod component_paint_tests;
pub mod conduit;
mod constraints;
pub mod coordinates;
#[cfg(test)]
mod coordinates_io_tests;
#[cfg(test)]
mod coordinates_tests;
pub mod cowork;
#[cfg(test)]
mod cowork_tests;
#[cfg(test)]
mod creeper_tests;
pub mod crosscheck;
pub mod crs;
mod csg;
#[cfg(test)]
mod curb_tests;
pub mod curtain;
#[cfg(test)]
mod curtain_grid_tests;
#[cfg(test)]
mod curtain_panel_opening_tests;
#[cfg(test)]
mod curtain_profile_tests;
#[cfg(test)]
mod curtain_shape_tests;
#[cfg(test)]
mod curtain_tests;
pub mod curves;
pub mod demand;
pub mod derived;
#[cfg(test)]
mod detail_item_tests;
#[cfg(test)]
mod detail_line_based_tests;
#[cfg(test)]
mod detail_order_tests;
pub mod dims;
pub mod dims3d;
mod door_dims;
#[cfg(test)]
mod door_dims_tests;
mod doors;
pub mod dormer_cut;
#[cfg(test)]
mod dormer_cut_tests;
pub mod downspout;
#[cfg(test)]
mod downspout_tests;
pub mod dps;
pub mod dr;
pub mod drainage;
pub mod draw;
pub mod draw_order;
pub mod drawing_plane;
#[cfg(test)]
mod dry_run_tests;
pub mod dxf;
#[cfg(test)]
mod eberick_tests;
pub mod electrical;
#[cfg(test)]
mod electrical_tests;
pub mod elevation;
pub mod elevation_types;
pub mod engine;
pub mod entrance;
pub mod export;
#[cfg(test)]
mod export_tests;
#[cfg(test)]
mod face_host_tests;
#[cfg(test)]
mod face_void_tests;
pub mod falls;
pub mod family;
#[cfg(test)]
mod family_angle_tests;
#[cfg(test)]
mod family_blend_tests;
#[cfg(test)]
mod family_clipboard_tests;
#[cfg(test)]
mod family_code_tests;
#[cfg(test)]
mod family_constraint_tests;
#[cfg(test)]
mod family_curve_tests;
#[cfg(test)]
mod family_cutting_tests;
#[cfg(test)]
mod family_elevation_tests;
#[cfg(test)]
mod family_face_tests;
#[cfg(test)]
mod family_fineness_tests;
#[cfg(test)]
mod family_form_subcategory_tests;
#[cfg(test)]
mod family_formula_inches_tests;
#[cfg(test)]
mod family_group_tests;
#[cfg(test)]
mod family_label_tests;
pub mod family_library;
#[cfg(test)]
mod family_library_tests;
#[cfg(test)]
mod family_model_line_view_tests;
#[cfg(test)]
mod family_nested_tests;
#[cfg(test)]
mod family_options_tests;
#[cfg(test)]
mod family_paint_tests;
#[cfg(test)]
mod family_parameter_tests;
pub mod family_parts;
#[cfg(test)]
mod family_parts_tests;
#[cfg(test)]
mod family_pin_tests;
#[cfg(test)]
mod family_pivot_tests;
#[cfg(test)]
mod family_plane_tests;
#[cfg(test)]
mod family_profile_constraints_tests;
#[cfg(test)]
mod family_profile_tests;
#[cfg(test)]
mod family_purge_tests;
#[cfg(test)]
mod family_route_tests;
#[cfg(test)]
mod family_section_tests;
#[cfg(test)]
mod family_shared_nested_tests;
#[cfg(test)]
mod family_sketch_lock_tests;
#[cfg(test)]
mod family_sketch_tests;
#[cfg(test)]
mod family_style_tests;
#[cfg(test)]
mod family_subcategory_tests;
#[cfg(test)]
mod family_text_type_tests;
#[cfg(test)]
mod family_transform_tests;
#[cfg(test)]
mod family_type_param_tests;
#[cfg(test)]
mod family_visibility_tests;
pub mod fascia;
#[cfg(test)]
mod fascia_level_tests;
#[cfg(test)]
mod fascia_rake_tests;
#[cfg(test)]
mod fascia_tests;
pub mod favorites;
#[cfg(test)]
mod file_extension_tests;
#[cfg(test)]
mod file_tests;
pub mod files;
pub mod fills;
mod fixtures;
#[cfg(test)]
mod flip_tests;
pub mod flips;
#[cfg(test)]
mod flow_tests;
mod font;
#[cfg(test)]
mod formula_visibility_tests;
pub mod framing;
#[cfg(test)]
mod framing_edit_tests;
#[cfg(test)]
mod framing_floor_hunt_tests;
#[cfg(test)]
mod framing_floor_output_tests;
#[cfg(test)]
mod framing_floor_tests;
#[cfg(test)]
mod framing_output_tests;
#[cfg(test)]
mod framing_roof_hunt2_tests;
#[cfg(test)]
mod framing_roof_hunt_tests;
#[cfg(test)]
mod framing_roof_output_tests;
#[cfg(test)]
mod framing_roof_tests;
#[cfg(test)]
mod framing_tag_tests;
#[cfg(test)]
mod framing_tests;
pub mod geo;
#[cfg(test)]
mod geo_bench;
#[cfg(test)]
mod geo_site_tests;
#[cfg(test)]
mod geo_tests;
pub mod geom;
#[cfg(test)]
mod georef_tests;
pub mod gltf;
pub mod glue;
#[cfg(test)]
mod glue_tests;
pub mod graphics;
pub mod grids;
pub mod groups;
pub mod gutter;
#[cfg(test)]
mod gutter_tests;
pub mod handles;
#[cfg(test)]
mod hanger_tests;
pub mod hangers;
#[cfg(test)]
mod hardscape_tests;
pub mod headings;
#[cfg(test)]
mod host_face_tests;
#[cfg(test)]
mod host_void_tests;
pub mod hosting;
#[cfg(test)]
mod hvac_tests;
pub mod hydrant;
pub mod ids;
pub mod ifc;
#[cfg(test)]
mod ifc_colour_tests;
#[cfg(test)]
mod ifc_exact_tests;
#[cfg(test)]
mod ifc_fascia_tests;
#[cfg(test)]
mod ifc_generic_tests;
#[cfg(test)]
mod ifc_geometry_tests;
#[cfg(test)]
mod ifc_member_tests;
#[cfg(test)]
mod ifc_sweep_tests;
#[cfg(test)]
mod ifc_wall_join_tests;
#[cfg(test)]
mod image_tests;
pub mod import;
pub mod imported;
#[cfg(test)]
mod imported_shape_tests;
pub mod inquiry;
pub mod insert;
pub mod irrigation;
#[cfg(test)]
mod join_cleanup_tests;
#[cfg(test)]
mod join_geometry_tests;
pub mod key_tables;
#[cfg(test)]
mod keynote_link_tests;
#[cfg(test)]
mod keynote_tests;
#[cfg(test)]
mod landscape_tests;
#[cfg(test)]
mod landxml_tests;
pub mod language;
pub mod lenient;
pub mod level_heads;
pub mod library;
#[cfg(test)]
mod lifecycle_tests;
pub mod lines;
pub mod link;
#[cfg(test)]
mod link_dims_tests;
#[cfg(test)]
mod links_tests;
pub mod loads;
#[cfg(test)]
mod low_poly_tests;
pub mod luxcore;
#[cfg(test)]
mod macro_files_tests;
pub mod map;
#[cfg(test)]
mod mass_blend_ifc_tests;
#[cfg(test)]
mod mass_blend_tests;
pub mod massing;
#[cfg(test)]
mod material_tests;
pub mod material_use;
#[cfg(test)]
mod material_use_tests;
pub mod materials;
pub mod member_axis;
pub mod member_finish;
pub mod member_shape;
pub mod memory;
pub mod mesh_in;
#[cfg(test)]
mod mesh_in_tests;
pub mod model;
pub mod names;
#[cfg(test)]
mod names_tests;
pub mod nbr5410;
pub mod nested_elements;
pub mod network;
pub mod ods;
mod opening_areas;
pub mod opening_heights;
#[cfg(test)]
mod opening_subcategory_tests;
#[cfg(test)]
mod openings_past_top_tests;
#[cfg(test)]
mod oracle_tests;
pub mod orient;
#[cfg(test)]
mod origin_tests;
pub mod osm;
#[cfg(test)]
mod osm_import_tests;
#[cfg(test)]
mod osm_plans_tests;
pub mod overlay;
pub mod paint;
pub mod panel_schedule;
#[cfg(test)]
mod parameter_tests;
pub mod parameters;
pub mod parts;
#[cfg(test)]
mod parts_host_tests;
#[cfg(test)]
mod parts_phase_tests;
#[cfg(test)]
mod parts_quantity_tests;
#[cfg(test)]
mod parts_tests;
pub mod pat;
pub mod pdf;
pub mod pdf_in;
pub mod pen;
#[cfg(test)]
mod phase_opening_tests;
pub mod phasing;
pub mod photos;
pub mod pick_walls;
#[cfg(test)]
mod pick_walls_tests;
pub mod places;
pub mod placing;
#[cfg(test)]
mod placing_tests;
#[cfg(test)]
mod plan_index_tests;
#[cfg(test)]
mod plant_family_tests;
#[cfg(test)]
mod planting_area_tests;
#[cfg(test)]
mod planting_tests;
pub mod plants;
pub mod plumbing;
pub mod printset;
pub mod priority;
#[cfg(test)]
mod priority_tests;
#[cfg(test)]
mod priority_volume_tests;
#[cfg(test)]
mod profile_cad_tests;
#[cfg(test)]
mod profile_template_tests;
pub mod progress;
pub mod project_info;
#[cfg(test)]
mod project_info_tests;
#[cfg(test)]
mod pset_tests;
pub mod publish;
#[cfg(test)]
mod publish_tests;
pub mod quantities;
#[cfg(test)]
mod quantities_tests;
#[cfg(test)]
mod rafter_cut_tests;
#[cfg(test)]
mod railing_check_tests;
#[cfg(test)]
mod railing_family_tests;
#[cfg(test)]
mod railing_posts_tests;
#[cfg(test)]
mod railing_profile_tests;
#[cfg(test)]
mod railing_starters_tests;
pub mod railings;
#[cfg(test)]
mod raised_wall_room_tests;
pub mod ral;
pub mod ramps;
#[cfg(test)]
mod read_only_tests;
pub mod ready_made;
pub mod rebar;
pub mod rebar_detail;
#[cfg(test)]
mod rebar_detail_tests;
#[cfg(test)]
mod rebar_tests;
pub mod rehost;
#[cfg(test)]
mod rehost_component_tests;
#[cfg(test)]
mod rehost_tests;
pub mod reinforce;
#[cfg(test)]
mod reinforce_tests;
pub mod relevel;
#[cfg(test)]
mod relevel_tests;
pub mod render;
#[cfg(test)]
mod renovation_tests;
pub mod reservoir;
#[cfg(test)]
mod revision_system_tests;
#[cfg(test)]
mod revision_table_tests;
#[cfg(test)]
mod revision_tag_tests;
#[cfg(test)]
mod revision_tests;
pub mod revisions;
#[cfg(test)]
mod roof_bearing_tests;
#[cfg(test)]
mod roof_follow_tests;
#[cfg(test)]
mod roof_plan_tests;
#[cfg(test)]
mod roof_plate_tests;
#[cfg(test)]
mod roof_slopes_tests;
#[cfg(test)]
mod room_area_tests;
#[cfg(test)]
mod room_bounds_tests;
#[cfg(test)]
mod room_finish_tests;
#[cfg(test)]
mod room_freeze_tests;
#[cfg(test)]
mod room_height_tests;
#[cfg(test)]
mod room_of_tests;
pub mod rooms;
pub mod routing;
#[cfg(test)]
mod run_join_tests;
pub mod runs;
pub mod sample;
pub mod scale;
#[cfg(test)]
mod scale_tests;
#[cfg(test)]
mod scene_memory_tests;
pub mod schedule;
pub mod schema;
pub mod scope_box;
#[cfg(test)]
mod scope_box_tests;
#[cfg(test)]
mod section_box_tests;
#[cfg(test)]
mod section_dimension_tests;
#[cfg(test)]
mod section_fineness_tests;
#[cfg(test)]
mod section_reference_tests;
pub mod segments;
pub mod selection;
pub mod shape_change;
#[cfg(test)]
mod shape_tests;
pub mod shared;
#[cfg(test)]
mod shared_parameter_tests;
pub mod shared_parameters;
pub mod sheet;
pub mod shell;
#[cfg(test)]
mod shell_tests;
pub mod shortcuts;
pub mod site;
#[cfg(test)]
mod site_tests;
pub mod size_text;
pub mod skeleton;
pub mod sketch;
pub mod snap;
pub mod soffit;
#[cfg(test)]
mod soffit_tests;
#[cfg(test)]
mod spot_coordinate_tests;
pub mod spots;
#[cfg(test)]
mod stair_dimension_tests;
#[cfg(test)]
mod stair_foot_tests;
#[cfg(test)]
mod stair_number_tests;
#[cfg(test)]
mod stair_pan_tests;
#[cfg(test)]
mod stair_side_tests;
#[cfg(test)]
mod stair_strip_tests;
#[cfg(test)]
mod stair_trim_tests;
pub mod stairs;
pub mod standards;
pub mod starters;
#[cfg(test)]
mod starters_tests;
pub mod starting_view;
#[cfg(test)]
mod starting_view_tests;
pub mod step;
pub mod storm;
pub mod styles;
pub mod subcategory;
#[cfg(test)]
mod surface_pattern_tests;
#[cfg(test)]
mod symbol_region_tests;
pub mod symbol_set;
pub mod table;
#[cfg(test)]
mod table_tests;
mod tag_sight;
pub mod takeoff;
pub mod text;
pub mod texture;
mod timber;
#[cfg(test)]
mod title_block_family_tests;
#[cfg(test)]
mod title_block_labels_tests;
#[cfg(test)]
mod title_block_sheet_tests;
#[cfg(test)]
mod toposurface_tests;
pub mod triad;
pub mod triangulation;
pub mod truss;
#[cfg(test)]
mod truss_run_tests;
#[cfg(test)]
mod truss_tests;
#[cfg(test)]
mod type_catalog_tests;
pub mod type_mark;
#[cfg(test)]
mod type_mark_tests;
pub mod underlay;
#[cfg(test)]
mod underlay_tests;
pub mod units;
#[cfg(test)]
mod units_tests;
#[cfg(test)]
mod unplaced_room_tests;
mod used_by;
#[cfg(test)]
mod vertical_tools_tests;
pub mod view3d;
#[cfg(test)]
mod view3d_duplicate_tests;
#[cfg(test)]
mod view3d_light_tests;
#[cfg(test)]
mod view3d_pivot_tests;
#[cfg(test)]
mod view3d_shadow_tests;
pub mod view_range;
#[cfg(test)]
mod view_range_tests;
pub mod viewport;
#[cfg(test)]
mod wall_mitre_tests;
#[cfg(test)]
mod wall_reveal_tests;
#[cfg(test)]
mod wall_sweep_tests;
#[cfg(test)]
mod wall_top_offset_tests;
pub mod walls;
pub mod water;
pub mod window_units;
#[cfg(test)]
mod window_units_tests;
#[cfg(test)]
mod work_plane_dialog_tests;
#[cfg(test)]
mod work_plane_tests;
pub mod workplane;
#[cfg(test)]
mod workplane_tests;
pub mod world;
pub mod xlsx;

pub use commands::{
    command_of, element_exact, element_json, element_json_with, floor_outline, floor_outline_faces, floor_outline_faces_of,
    floor_outline_only, opening_of, roof_footprint, run_category_of, runs_of, stood_of,
};

#[cfg(test)]
mod building_plan_tests;
#[cfg(test)]
mod components_area_tests;
#[cfg(test)]
mod connector_tests;
#[cfg(test)]
mod delete_type_tests;
#[cfg(test)]
mod detail_tests;
#[cfg(test)]
mod dimension_edit_tests;
#[cfg(test)]
mod dimension_marker_tests;
#[cfg(test)]
mod dimension_tests;
#[cfg(test)]
mod door_plan_tests;
#[cfg(test)]
mod drafting_tests;
#[cfg(test)]
mod line_tests;
#[cfg(test)]
mod mep_tests;
#[cfg(test)]
mod network_tests;
#[cfg(test)]
mod panel_schedule_tests;
#[cfg(test)]
mod panel_tests;
#[cfg(test)]
mod plan_fineness_tests;
#[cfg(test)]
mod plan_view_tests;
#[cfg(test)]
mod plugin_query_tests;
#[cfg(test)]
mod plugin_workflow_tests;
#[cfg(test)]
mod purge_tests;
#[cfg(test)]
mod room_outline_tests;
#[cfg(test)]
mod room_plan_tests;
pub mod steel;
pub mod steel_library;
#[cfg(test)]
mod steel_tests;
#[cfg(test)]
mod structure_tests;
pub mod survey;
#[cfg(test)]
mod survey_tests;
pub mod tag_drawn;
#[cfg(test)]
mod tag_drawn_tests;
pub(crate) mod tag_hosts;
#[cfg(test)]
mod tag_hosts_tests;
#[cfg(test)]
mod tag_orientation_tests;
pub mod tag_parts;
#[cfg(test)]
mod tag_parts_tests;
#[cfg(test)]
mod tag_section_tests;
pub mod tag_spots;
#[cfg(test)]
mod tag_spots_tests;
pub mod tag_types;
#[cfg(test)]
mod tag_types_tests;
#[cfg(test)]
mod takeoff_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod text_tests;
#[cfg(test)]
mod wall_function_tests;

#[cfg(test)]
mod member_shape_tests;
#[cfg(test)]
mod profile_tests;
pub mod profiles;
pub mod project_geometry;
#[cfg(test)]
mod project_relation_tests;
#[cfg(test)]
mod project_void_tests;
#[cfg(test)]
mod segment_tests;
#[cfg(test)]
mod split_segments_tests;
#[cfg(test)]
mod wall_quantity_tests;

#[cfg(test)]
mod ods_catalogue_tests;
mod odt;
#[cfg(test)]
mod odt_tests;
pub mod standard_colors;
mod sun;
