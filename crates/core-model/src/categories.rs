//! Category names as commands and files write them: lower case, no spaces or punctuation, singular.

/// `walls` → `wall`: categories in any case, singular or plural.
pub fn category(s: &str) -> String {
    // `structural column` and `structural_column` are `structuralcolumn`.
    let s: String = s.to_ascii_lowercase().chars().filter(char::is_ascii_alphanumeric).collect();
    // `mass` and `switch` end in the plural's letter, and an accessory's plural isn't made by it.
    match s.as_str() {
        "mass" | "masses" => "mass".into(),
        "switch" | "switches" => "switch".into(),
        "pipeaccessory" | "pipeaccessories" => "pipeaccessory".into(),
        "scopebox" | "scopeboxes" => "scopebox".into(),
        _ => s.trim_end_matches('s').to_string(),
    }
}
