//! File helpers the model does not need to know about: the extensions of BIMCraft's files, an XLSX workbook, and ODT
//! templates. `bimcraft-core` re-exports these modules, so their paths are unchanged.

pub mod files;
#[cfg(feature = "odt")]
pub mod odt;
pub mod xlsx;
