// Optional native model provider. A build choice, never read from a document.
// Only trusted source supplied explicitly by the person compiling the application.
#[cfg_attr(test, allow(dead_code))]
fn select_model_provider() -> Result<(), String> {
    println!("cargo:rustc-check-cfg=cfg(model_provider)");
    println!("cargo:rerun-if-env-changed=BIMCRAFT_MODEL_PROVIDER");
    let Some(path) = provider_path(std::env::var_os("BIMCRAFT_MODEL_PROVIDER"))? else { return Ok(()) };
    println!("cargo:rerun-if-changed={path}/provider.version");
    println!("cargo:rustc-env=BIMCRAFT_PROVIDER_ROOT={path}");
    println!("cargo:rustc-cfg=model_provider");
    Ok(())
}

fn provider_path(root: Option<std::ffi::OsString>) -> Result<Option<String>, String> {
    let Some(root) = root.filter(|p| !p.is_empty()) else { return Ok(None) };
    let root = std::path::PathBuf::from(root);
    if !root.is_absolute() {
        return Err("BIMCRAFT_MODEL_PROVIDER must be an absolute path".into());
    }
    let marker = root.join("provider.version");
    let text = std::fs::read_to_string(&marker).map_err(|e| format!("{}: {e}", marker.display()))?;
    if text.trim() != "model-provider/1" {
        return Err(format!("Unsupported model provider API in {}", marker.display()));
    }
    let path = root.to_str().ok_or("Provider path is not UTF-8")?.replace('\\', "/");
    if path.contains(['\n', '\r']) {
        return Err("Invalid provider path".into());
    }
    Ok(Some(path))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn disabled_by_default() {
        assert_eq!(provider_path(None).unwrap(), None);
        assert_eq!(provider_path(Some("".into())).unwrap(), None);
        assert!(provider_path(Some("project/relative".into())).is_err());
    }
    #[test]
    fn require_a_known_marker() {
        let root = std::env::temp_dir().join(format!("model-provider-test-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let marker = root.join("provider.version");
        let probe = || provider_path(Some(root.clone().into_os_string()));
        assert!(probe().is_err());
        std::fs::write(&marker, "model-provider/2").unwrap();
        assert!(probe().is_err());
        std::fs::write(&marker, "model-provider/1\n").unwrap();
        assert!(probe().unwrap().is_some());
        std::fs::remove_file(marker).unwrap();
        std::fs::remove_dir(root).unwrap();
    }
}
