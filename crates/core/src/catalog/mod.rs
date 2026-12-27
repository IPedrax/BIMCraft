//! The command catalog's search: metadata, localized keywords, ranking, and the capability evals.
//!
//! Search is deliberately shared by the CLI, the MCP server and `list_commands`: one predicate means a query finds
//! the same commands everywhere. English keywords live in the registry; translations are `<lang>.json` files under
//! `translations/`, with keys `command.<id>.keywords` (arrays of words and task phrases).

pub mod evals;

use std::sync::OnceLock;

use serde_json::{Map, Value, json};

use crate::engine::Command;

/// Russian keywords and task phrases, compiled into the binary from `translations/ru.json`.
fn localized_table() -> &'static Map<String, Value> {
    static TABLE: OnceLock<Map<String, Value>> = OnceLock::new();
    TABLE.get_or_init(|| {
        serde_json::from_str::<Value>(include_str!("../../../../translations/ru.json"))
            .ok()
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default()
    })
}

/// Localized keywords and phrases of command `id` from `translations/ru.json`.
pub fn localized_keywords(id: &str) -> Vec<String> {
    let table = localized_table();
    let list = table
        .get(&format!("command.{id}.keywords"))
        .or_else(|| table.get("command").and_then(|commands| commands.get(id)).and_then(|entry| entry.get("keywords")));
    list.and_then(Value::as_array).map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect()).unwrap_or_default()
}

/// A command's effective keywords: its explicit list, or the words of its id when it has none of its own.
pub fn keywords_of(c: &Command) -> Vec<&'static str> {
    if !c.keywords.is_empty() {
        return c.keywords.to_vec();
    }
    let mut out: Vec<&'static str> = c.id.split('_').filter(|w| !w.is_empty()).collect();
    if out.is_empty() {
        out.push(c.id);
    }
    out
}

/// Keywords of a catalog JSON entry, explicit or derived from its id.
fn entry_keywords(entry: &Value) -> Vec<String> {
    let explicit: Vec<String> = entry
        .get("keywords")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
        .unwrap_or_default();
    if !explicit.is_empty() {
        return explicit;
    }
    entry
        .get("id")
        .and_then(Value::as_str)
        .map(|id| id.split('_').filter(|w| !w.is_empty()).map(str::to_string).collect())
        .unwrap_or_default()
}

fn string_of(v: Option<&Value>) -> Vec<String> {
    match v {
        Some(Value::String(s)) => vec![s.clone()],
        Some(Value::Array(a)) => a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect(),
        _ => Vec::new(),
    }
}

fn lowercase(s: &str) -> String {
    s.to_lowercase()
}

/// Whether `text` contains the whole query, and how many query tokens it contains.
fn text_hits(text: &str, query: &str, tokens: &[String]) -> (bool, Vec<usize>) {
    let low = lowercase(text);
    let mut hits = Vec::new();
    for (i, t) in tokens.iter().enumerate() {
        if low.contains(t.as_str()) {
            hits.push(i);
        }
    }
    (!query.is_empty() && low.contains(query), hits)
}

/// The four search tiers of a catalog entry: id/label/menu/shortcut, keywords/phrases, see_also, and (with `docs`) params.
fn tier_hit(tier: &[String], query: &str, tokens: &[String], seen: &mut [bool]) -> (bool, bool) {
    let mut full = false;
    let mut any = false;
    for text in tier {
        let (f, hits) = text_hits(text, query, tokens);
        full |= f;
        for i in hits {
            seen[i] = true;
            any = true;
        }
    }
    (full, any)
}

/// Ranks `all` by `filter` and returns the array. `docs` also searches parameter text, `brief` keeps `id`, `label` and `menu` only.
pub fn filter_catalog(all: &Value, filter: &str, docs: bool, brief: bool) -> Value {
    let Some(list) = all.as_array() else { return json!([]) };
    let query = lowercase(filter.trim());
    if query.is_empty() {
        return Value::Array(list.iter().map(|e| if brief { brief_entry(e) } else { e.clone() }).collect());
    }
    let stop = [
        "the", "and", "for", "with", "how", "what", "that", "this", "from", "into", "not", "are", "can", "you", "как", "что", "это", "для",
        "при", "или", "над", "под", "без",
    ];
    let tokens: Vec<String> =
        query.split_whitespace().filter(|t| t.chars().count() >= 3 && !stop.contains(t)).map(str::to_string).collect();
    let mut ranked: Vec<((u8, usize, usize, usize), Value)> = Vec::new();
    for (index, entry) in list.iter().enumerate() {
        let id = entry.get("id").and_then(Value::as_str).unwrap_or_default();
        let mut primary = string_of(entry.get("id"));
        primary.extend(string_of(entry.get("label")));
        primary.extend(string_of(entry.get("menu")));
        primary.extend(string_of(entry.get("aliases")));
        primary.extend(string_of(entry.get("shortcut")));
        let mut words = entry_keywords(entry);
        words.extend(string_of(entry.get("phrases")));
        words.extend(localized_keywords(id));
        let see = string_of(entry.get("see_also"));
        let doc_text = if docs { string_of(entry.get("params")) } else { Vec::new() };
        let tiers: [&[String]; 4] = [&primary, &words, &see, &doc_text];
        let mut full_tier: Option<usize> = None;
        let mut token_tier: Option<usize> = None;
        let mut matched_tokens = vec![false; tokens.len()];
        for (ti, tier) in tiers.iter().enumerate() {
            if tier.is_empty() {
                continue;
            }
            let (full, any) = tier_hit(tier, &query, &tokens, &mut matched_tokens);
            if full && full_tier.is_none() {
                full_tier = Some(ti);
            }
            if any && token_tier.is_none() {
                token_tier = Some(ti);
            }
        }
        let token_total = matched_tokens.iter().filter(|b| **b).count();
        let (full, tier) = match (full_tier, token_tier) {
            (None, None) => continue,
            (Some(t), _) => (true, t),
            (None, Some(t)) => (false, t),
        };
        // The command whose id it is comes before the many whose words hold it.
        let key = match full {
            _ if id.eq_ignore_ascii_case(&query) => (0u8, 0, 0, index),
            true => (1, tier, usize::MAX - token_total, index),
            false => (2, usize::MAX - token_total, tier, index),
        };
        ranked.push((key, if brief { brief_entry(entry) } else { entry.clone() }));
    }
    ranked.sort_by_key(|(key, _)| *key);
    Value::Array(ranked.into_iter().map(|(_, v)| v).collect())
}

/// Whether `entry` is the command whose id `filter` is, in any case.
pub fn is_id(entry: Option<&Value>, filter: &str) -> bool {
    entry.and_then(|e| e.get("id")).and_then(Value::as_str).is_some_and(|id| id.eq_ignore_ascii_case(filter.trim()))
}

/// What a search found, short enough to read: each entry with only its `keep` fields, when there is no `filter`, when it
/// matches more than `most`, or when it is an entry's id, which stays whole. None when they are few enough to give whole.
pub fn listed(found: &[Value], filter: &str, most: usize, keep: &[&str]) -> Option<Vec<Value>> {
    let most = if is_id(found.first(), filter) { most.min(1) } else { most };
    if !filter.trim().is_empty() && found.len() <= most {
        return None;
    }
    let heading = |c: &Value| Value::Object(keep.iter().filter_map(|key| Some((key.to_string(), c.get(*key)?.clone()))).collect());
    Some(found.iter().map(|c| if is_id(Some(c), filter) { c.clone() } else { heading(c) }).collect())
}

fn brief_entry(entry: &Value) -> Value {
    json!({
        "id": entry.get("id").cloned().unwrap_or(Value::Null),
        "label": entry.get("label").cloned().unwrap_or(Value::Null),
        "menu": entry.get("menu").cloned().unwrap_or(Value::Null),
    })
}

/// Whether `filter` finds the command `id` in `all`, optionally searching parameter text too.
pub fn catalog_matches(all: &Value, id: &str, filter: &str, docs: bool) -> bool {
    filter_catalog(all, filter, docs, false)
        .as_array()
        .is_some_and(|rows| rows.iter().any(|r| r.get("id").and_then(Value::as_str) == Some(id)))
}

/// The catalog's ids for `filter`, in ranked order.
pub fn ids_for(all: &Value, filter: &str, docs: bool) -> Vec<String> {
    filter_catalog(all, filter, docs, false)
        .as_array()
        .map(|rows| rows.iter().filter_map(|r| r.get("id").and_then(Value::as_str).map(str::to_string)).collect())
        .unwrap_or_default()
}

/// Levenshtein distance between two short field names, for "did you mean" hints.
pub fn distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut cur = vec![i + 1; b.len() + 1];
        for (j, cb) in b.iter().enumerate() {
            let cost = usize::from(ca != cb);
            cur[j + 1] = (prev[j + 1] + 1).min(cur[j] + 1).min(prev[j] + cost);
        }
        prev = cur;
    }
    prev.last().copied().unwrap_or(a.len())
}

/// The nearest candidate within `max` edits of `word`, preferring the smallest distance.
pub fn nearest<'a>(word: &str, candidates: impl IntoIterator<Item = &'a str>, max: usize) -> Option<&'a str> {
    candidates.into_iter().map(|c| (distance(word, c), c)).filter(|(d, _)| *d <= max).min_by_key(|(d, c)| (*d, *c)).map(|(_, c)| c)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine;

    fn found(filter: &str, docs: bool) -> Vec<String> {
        ids_for(&engine::catalog(), filter, docs)
    }

    fn has_all(filter: &str, expected: &[&str]) {
        let ids = found(filter, false);
        for id in expected {
            assert!(ids.iter().any(|x| x == id), "filter `{filter}` should find `{id}`; got {ids:?}");
        }
    }

    #[test]
    fn list_commands_finds_the_profile_command_by_its_words() {
        has_all("profile", &["edit_profile"]);
        has_all("профиль", &["edit_profile"]);
        has_all("wall profile", &["edit_profile", "wall"]);
        has_all("edit profile", &["edit_profile"]);
        has_all("contour", &["edit_profile"]);
        has_all("opening", &["opening", "edit_profile"]);
    }

    #[test]
    fn list_commands_finds_a_command_by_a_russian_word() {
        has_all("профиль", &["edit_profile"]);
        has_all("витраж", &["glazing", "edit_profile"]);
        has_all("проём", &["opening"]);
    }

    #[test]
    fn list_commands_with_docs_matches_parameter_text() {
        let ids = found("profile", true);
        assert!(ids.iter().any(|x| x == "edit_profile") && ids.iter().any(|x| x == "modify"), "{ids:?}");
    }

    #[test]
    fn the_section_7_acceptance_table_passes() {
        for (filter, expected) in [
            ("profile", &["edit_profile"][..]),
            ("профиль", &["edit_profile"]),
            ("wall profile", &["edit_profile", "wall"]),
            ("edit profile", &["edit_profile"]),
            ("contour", &["edit_profile"]),
            ("opening", &["opening", "edit_profile"]),
            ("отверстие", &["opening", "edit_profile"]),
            ("проём", &["opening"]),
            ("hole", &["opening"]),
            ("glazing", &["glazing", "edit_profile"]),
            ("витраж", &["glazing", "edit_profile"]),
            ("остекление", &["glazing"]),
            ("fronton", &["glazing", "edit_profile"]),
            ("фронтон", &["glazing", "edit_profile"]),
            ("треугольный фронтон", &["edit_profile"]),
            ("остеклить фронтон", &["glazing"]),
            ("прорезать проём", &["opening", "edit_profile"]),
            ("curtain", &["curtain_part", "curtain_grid", "curtain_segment", "curtain_parts", "curtain_panel_wall"]),
            ("schema", &["schema"]),
            ("capabilities", &["capabilities"]),
            ("shape", &["edit_shape", "add_point", "add_split_line", "reset_shape"]),
            ("пустота", &["opening", "shaft"]),
            ("void", &["opening", "shaft"]),
        ] {
            has_all(filter, expected);
        }
    }

    #[test]
    fn every_command_has_keywords() {
        for c in engine::commands() {
            let keywords = keywords_of(c);
            assert!(!keywords.is_empty(), "command `{}` has no keywords", c.id);
            for word in keywords {
                assert!(!word.trim().is_empty(), "command `{}` has an empty keyword", c.id);
                assert!(word.chars().count() <= 24, "command `{}` keyword `{word}` is longer than 24 characters", c.id);
                assert!(!word.chars().any(char::is_whitespace), "command `{}` keyword `{word}` has a space", c.id);
            }
            for other in c.see_also {
                assert!(engine::find(other).is_some(), "command `{}` points at unknown command `{other}`", c.id);
            }
            assert!(!c.since.is_empty(), "command `{}` has no since", c.id);
        }
    }

    /// Every command there is, whatever its area, is found by its own id, first, and by its label.
    #[test]
    fn every_command_is_found_by_its_id_and_its_label() {
        let all = engine::catalog();
        for c in engine::commands() {
            assert_eq!(ids_for(&all, c.id, false).first().map(String::as_str), Some(c.id), "`{}` by its id", c.id);
            assert!(catalog_matches(&all, c.id, c.label, false), "`{}` by its label `{}`", c.id, c.label);
        }
    }

    #[test]
    fn matches_are_listed_by_their_headings_when_many_or_beside_the_one_whose_id_it_is() {
        let found = [json!({"id": "wall", "params": "{}"}), json!({"id": "wall_sweep", "params": "{}"})];
        assert_eq!(listed(&found, "wal", 2, &["id"]), None);
        assert_eq!(listed(&found, "wal", 1, &["id"]), Some(vec![json!({"id": "wall"}), json!({"id": "wall_sweep"})]));
        assert_eq!(listed(&found[..1], "wall", 9, &["id"]), None);
        assert_eq!(listed(&found, "Wall", 9, &["id"]), Some(vec![found[0].clone(), json!({"id": "wall_sweep"})]));
        assert_eq!(listed(&found, "", 9, &["id"]), Some(vec![json!({"id": "wall"}), json!({"id": "wall_sweep"})]));
    }

    #[test]
    fn keyword_translations_cover_commands_which_name_keywords() {
        for c in engine::commands().iter().filter(|c| !c.keywords.is_empty()) {
            let localized = localized_keywords(c.id);
            assert!(!localized.is_empty(), "translations/ru.json misses command.{}.keywords", c.id);
        }
    }

    #[test]
    fn descriptions_carry_a_concrete_example() {
        for id in ["edit_profile", "glazing", "opening", "edit_shape"] {
            let c = engine::find(id).unwrap_or_else(|| panic!("no command `{id}`"));
            let has_example = c.params.contains("for example")
                || c.params.contains("For example")
                || c.params.contains("например")
                || c.params.contains('[');
            assert!(has_example, "`{id}` params has no concrete example: {}", c.params);
            assert!(!c.phrases.is_empty(), "`{id}` has no phrases");
            let all = engine::catalog();
            for phrase in c.phrases {
                assert!(catalog_matches(&all, id, phrase, false), "`{id}` is not found by its phrase `{phrase}`");
            }
        }
    }

    #[test]
    fn the_edit_profile_menu_matches_the_ribbon() {
        let c = engine::find("edit_profile").unwrap_or_else(|| panic!("no edit_profile"));
        assert_eq!(c.label, "Edit Profile");
        assert_eq!(c.menu, Some("Modify | Walls"));
        assert_eq!(c.shortcut(), None);
    }

    #[test]
    fn list_commands_brief_returns_no_parameter_text() {
        let all = engine::catalog();
        let full = filter_catalog(&all, "profile", false, false);
        let brief = filter_catalog(&all, "profile", false, true);
        assert!(full.to_string().len() > brief.to_string().len());
        for row in brief.as_array().into_iter().flatten() {
            assert!(row.get("params").is_none() && row.get("keywords").is_none() && row.get("see_also").is_none(), "{row}");
            assert!(row.get("id").is_some() && row.get("label").is_some() && row.get("menu").is_some(), "{row}");
        }
    }
}
