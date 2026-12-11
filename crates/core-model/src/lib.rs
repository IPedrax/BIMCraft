//! The model's foundations: plan geometry, ids and GUIDs, shared definitions, units and the offline world map.
//! `bimcraft-core` re-exports these modules, so `bimcraft_core::geom::P2` and `bimcraft_core::units::Units` keep their
//! paths; this crate is the first step of the split in `docs/build-features.md`, and nothing here knows about a file, a
//! view or a command.

pub mod categories;
pub mod codec;
pub mod colour;
pub mod crs;
pub mod geom;
pub mod ids;
pub mod ifc_data;
pub mod params;
pub mod shared;
pub mod skeleton;
pub mod units;
pub mod world;
