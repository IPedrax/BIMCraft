//! The building codes BIMCraft ships: `data/codes/<discipline>/<code>.json`, one file a code, and the region presets of
//! `data/codes/presets.json`. A new country is a new file here and a line below; a test fails on a file of the folder
//! that isn't listed.

use super::{BuildingCode, Preset};

/// Each file, by its path under `data/codes/`.
macro_rules! files {
    ($($path:literal),* $(,)?) => {
        pub(crate) const FILES: &[(&str, &str)] = &[$(($path, include_str!(concat!("../../data/codes/", $path)))),*];
    };
}

files! {
    "architectural/generic.json",
    "architectural/nbr-9050.json",
    "architectural/nbr-9077.json",
    "architectural/ibc.json",
    "architectural/din.json",
    "architectural/jis.json",
    "architectural/it-dm-1975.json",
    "architectural/it-fvg.json",
    "architectural/ua-dbn.json",
    "architectural/qcvn-04-2021.json",
    "architectural/qcvn-06-2022.json",
    "structural/generic.json",
    "structural/nbr-6118.json",
    "structural/nbr-6118@2014.json",
    "structural/eurocode.json",
    "structural/ro-na.json",
    "structural/tcvn-5574-2018.json",
    "structural/uk-na.json",
    "structural/aisc-360.json",
    "structural/csa-s16.json",
    "structural/as-4100.json",
    "structural/jp-steel.json",
    "structural/gb-50017.json",
    "electrical/generic.json",
    "electrical/nbr-5410.json",
    "electrical/celesc.json",
    "electrical/cemig.json",
    "electrical/fecoergs.json",
    "electrical/hidropan.json",
    "electrical/energisa.json",
    "electrical/equatorial.json",
    "electrical/copel.json",
    "electrical/cpfl.json",
    "electrical/enel.json",
    "electrical/rebt.json",
    "electrical/rtiebt.json",
    "electrical/nf-c-14-100.json",
    "electrical/nec.json",
    "electrical/qcvn-12-2014.json",
    "mechanical/generic.json",
    "mechanical/en-ducts.json",
    "mechanical/ashrae-62-1.json",
    "mechanical/tcvn-5687-2024.json",
    "plumbing/generic.json",
    "plumbing/iso-pipes.json",
    "plumbing/nbr.json",
    "plumbing/cbpmesp-it22.json",
    "plumbing/hec-22.json",
    "plumbing/ipc.json",
    "plumbing/irrigation.json",
    "plumbing/tcvn-4513-4474.json",
}

/// Every code the files hold. One that doesn't read is left out, which a test keeps from happening.
pub(crate) fn read() -> Vec<BuildingCode> {
    FILES.iter().filter_map(|(_, text)| serde_json::from_str::<BuildingCode>(text).ok()).collect()
}

/// The region presets.
pub(crate) fn presets() -> Vec<Preset> {
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct File {
        presets: Vec<Preset>,
    }
    serde_json::from_str::<File>(include_str!("../../data/codes/presets.json")).map(|f| f.presets).unwrap_or_default()
}
