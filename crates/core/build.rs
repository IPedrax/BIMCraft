use std::path::Path;

fn main() -> Result<(), String> {
    select_model_provider()?;
    let root = std::env::var("CARGO_MANIFEST_DIR").map_err(|e| e.to_string())?;
    let out = std::env::var("OUT_DIR").map_err(|e| e.to_string())?;
    bimcraft_i18n::catalog::compile(&Path::new(&root).join("../../translations/project"), &Path::new(&out).join("catalogs.rs"))
}

include!("../../build-support/model_provider.rs");
