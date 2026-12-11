//! The building code commands: `building_code` (choose, amend, change, save, delete), `building_code_export` and
//! `building_code_import` (XML), `code_rules` (what is in force and why), `site_climate` and `code_check`.

use std::collections::BTreeSet;

use serde_json::{Map, Value, json};

use super::{BuildingCode, Codes, Discipline, Kind, Layer, ORDER, Source, layered, own_name, resolve_in, section_def, sections};

pub(crate) fn absent(v: Option<&Value>) -> bool {
    matches!(v, None | Some(Value::Null))
}

/// The discipline `p` names, architectural where it names none.
pub fn in_force(codes: &Codes, d: Discipline, name: &str) -> BuildingCode {
    let layers = codes.layers(d);
    let base = layers[0];
    let mut keys: BTreeSet<String> = layers.iter().flat_map(|c| c.sections.keys().cloned()).collect();
    keys.extend(codes.choice(d).changes.keys().cloned());
    let named: Vec<String> = layers.iter().map(|c| c.named()).collect();
    let mut out = BuildingCode {
        code: name.to_string(),
        discipline: d,
        name: name.to_string(),
        region: base.region.clone(),
        references: layers.iter().flat_map(|c| c.references.clone()).collect::<Vec<_>>(),
        note: format!("The project's own, based on {}.", named.join(" + ")),
        based_on: if base.based_on.is_empty() { base.code.clone() } else { base.based_on.clone() },
        ..BuildingCode::default()
    };
    out.references.dedup();
    out.references.truncate(50);
    for key in keys {
        let r = resolve_in(codes, d, &key);
        for k in r.value.keys() {
            let at = format!("{key}.{k}");
            if r.from.get(k) == Some(&Layer::Project) {
                out.sources.insert(at.clone(), Source::Text(format!("{name}: the project's own number")));
                out.kinds.insert(at, Kind::Assumption);
                continue;
            }
            if let Some(s) = r.sources.get(k) {
                out.sources.insert(at.clone(), Source::Text(s.clone()));
            }
            if let Some(kind) = r.kinds.get(k).filter(|k| **k != Kind::Requirement) {
                out.kinds.insert(at, *kind);
            }
        }
        out.sections.insert(key, Value::Object(r.value));
    }
    out
}

/// The rules in force for discipline `d` as codes of the project's own, the first called `name`: `in_force`, whole as it
/// was, and where more than one layer holds a utility's or a country's method whole (`WHOLE`), each of those layers' methods
/// as an amendment over it, in the layers' order, so that one utility held under another keeps its own method once exported
/// or saved (one code keeps one method a section). The last of them is the method in force, which the first holds too.
pub fn in_force_layered(codes: &Codes, d: Discipline, name: &str) -> Result<Vec<BuildingCode>, String> {
    let base = in_force(codes, d, name);
    let layers = codes.layers(d);
    // Every method held, once more than one layer holds any: which answers depends on the layers' order across keys too (a
    // utility's entrance in one layer, its unit demand in another), so each layer's methods keep their place.
    let whole: Vec<&str> = super::WHOLE.iter().filter(|(wd, _)| *wd == d).map(|(_, k)| *k).collect();
    let holders = layers.iter().filter(|c| whole.iter().any(|k| c.sections.contains_key(*k))).count();
    let split: Vec<&str> =
        if holders > 1 { whole.into_iter().filter(|k| layers.iter().any(|c| c.sections.contains_key(*k))).collect() } else { Vec::new() };
    if split.is_empty() {
        return Ok(vec![base]);
    }
    let of_key = |at: &str, key: &str| at == key || at.starts_with(&format!("{key}."));
    // Each amendment is named after the code and the layer it keeps, never a name the project or BIMCraft has.
    let mut taken: Vec<String> = codes.own.iter().filter(|k| k.discipline == d).map(|k| k.code.to_lowercase()).collect();
    taken.push(base.name.to_lowercase());
    let mut out = Vec::new();
    for layer in &layers {
        let mut a = BuildingCode {
            discipline: d,
            region: layer.region.clone(),
            note: format!("{} as the project holds it under {}.", layer.named(), base.name),
            based_on: if layer.based_on.is_empty() { layer.code.clone() } else { layer.based_on.clone() },
            amends: base.name.clone(),
            documents: layer.documents.clone(),
            ..BuildingCode::default()
        };
        for key in split.iter().filter(|k| layer.sections.contains_key(**k)) {
            let Some(w) = super::whole_section(layer, key) else { continue };
            a.sections.insert((*key).to_string(), Value::Object(w));
            a.sources.extend(layer.sources.iter().filter(|(at, _)| of_key(at, key)).map(|(k, s)| (k.clone(), s.clone())));
            a.kinds.extend(layer.kinds.iter().filter(|(at, _)| of_key(at, key)).map(|(k, s)| (k.clone(), *s)));
        }
        if a.sections.is_empty() {
            continue;
        }
        // No name left that fits beside the others: refused, rather than one amendment taking another's place.
        a.code = amendment_name(&base.name, &layer.code, &taken).ok_or_else(|| {
            format!(
                "no name of {} characters is left for {}'s method beside `{}`: give a shorter name",
                super::MAX_NAME,
                layer.code,
                base.name
            )
        })?;
        a.name = a.code.clone();
        taken.push(a.code.to_lowercase());
        out.push(a);
    }
    Ok(std::iter::once(base).chain(out).collect())
}

/// A name for the amendment that keeps layer `layer` of the code called `base`: `<base> · <layer>`, the base's part cut to
/// fit, numbered past any name `taken` or BIMCraft's, so it never stands for another code.
pub(super) fn amendment_name(base: &str, layer: &str, taken: &[String]) -> Option<String> {
    for n in 1..1000 {
        let tail = if n == 1 { format!(" · {layer}") } else { format!(" · {layer} ({n})") };
        let room = super::MAX_NAME.saturating_sub(tail.chars().count());
        let name = format!("{}{tail}", base.chars().take(room).collect::<String>().trim_end());
        if !taken.contains(&name.to_lowercase()) && own_name(&name).is_ok_and(|ok| ok == name) {
            return Some(name);
        }
    }
    None
}

/// The rules of section `key` the project changed, with their values, that are no longer its layers' own.
pub(crate) fn trimmed(codes: &Codes, d: Discipline, key: &str, changed: Map<String, Value>) -> Map<String, Value> {
    let own = layered(codes, d, key).value;
    changed
        .into_iter()
        .filter(|(k, v)| match own.get(k) {
            Some(o) => o != v && o.as_f64().zip(v.as_f64()).is_none_or(|(a, b)| a != b),
            None => true,
        })
        .collect()
}

/// What discipline `d` of `codes` says: its base and amendments, the rules in force by section, what the project
/// changed, and every code it may choose.
pub fn said(codes: &Codes, d: Discipline) -> Value {
    let base = codes.base(d);
    let layers = codes.layers(d);
    let mut in_force = Map::new();
    let mut changes = Map::new();
    for def in sections().iter().filter(|s| s.discipline == d) {
        let r = resolve_in(codes, d, def.key);
        if r.value.is_empty() {
            continue;
        }
        let changed: Vec<&String> = r.from.iter().filter(|(_, l)| **l == Layer::Project).map(|(k, _)| k).collect();
        if !changed.is_empty() {
            changes.insert(def.key.into(), json!(changed));
        }
        in_force.insert(def.key.into(), Value::Object(r.value));
    }
    let gone: Vec<Value> =
        codes.editions_gone(d).into_iter().map(|(code, pinned, now)| json!({"code": code, "pinned": pinned, "now": now})).collect();
    let mut out = json!({
        "discipline": d.key(),
        "code": base.code,
        "name": base.name,
        "edition": base.edition,
        "region": base.region,
        "references": base.references,
        "note": base.note,
        "based_on": base.based_on,
        "checked": base.checked,
        "custom": codes.own.iter().any(|k| k.code == base.code && k.discipline == d),
        "amendments": layers.iter().skip(1).map(|c| json!({
            "code": c.code, "name": c.name, "edition": c.edition, "amends": c.amends,
            "custom": codes.own.iter().any(|k| k.code == c.code && k.discipline == d),
        })).collect::<Vec<_>>(),
        "editions": codes.choice(d).editions,
        "editions_gone": gone,
        "sections": in_force,
        "changes": changes,
        "all": codes.all(d).map(|(k, own)| json!({
            "code": k.code, "name": k.name, "region": k.region, "edition": k.edition, "references": k.references, "note": k.note,
            "custom": own, "amends": k.amends, "checked": !k.checked.is_empty(),
        })).collect::<Vec<_>>(),
    });
    // The stairs' rules and what of them the project changed, as #386 answered, for the architectural discipline.
    if d == Discipline::Architectural {
        let r = resolve_in(codes, d, "stairs");
        out["stairs"] = Value::Object(r.value.clone());
        out["changed"] = json!(ORDER.iter().filter(|k| r.from.get(**k) == Some(&Layer::Project)).collect::<Vec<_>>());
    }
    out
}

/// `building_code`: a discipline's code chosen, its amendments, its rules changed (the project's, or an amendment's), kept
/// under a name, an amendment made, or one taken away.
pub(crate) fn full(left: Vec<String>) -> Result<(), String> {
    match left.first() {
        None => Ok(()),
        Some(first) => Err(format!(
            "the project holds up to {} of each electrical setting, and {first} would be past that; take one away in the same change",
            crate::electrical::MAX_VOLTAGES
        )),
    }
}

/// Rules to change, by section.
pub(crate) type Patches = Vec<(String, Map<String, Value>)>;

/// `patches` laid into amendment `target` of discipline `d`, or `reset` taken out of it: a rule set to null leaves it, so the
/// layers under it give it again. One of BIMCraft's is copied as the project's own first, under its name; a reset of the
/// whole of such a copy takes the copy away, and of a section gives it the library's section back.
pub(crate) fn amend_rules(
    next: &mut Codes,
    d: Discipline,
    target: &str,
    reset: Option<Option<String>>,
    patches: Patches,
) -> Result<(), String> {
    let library = next.library_of(d, target);
    if !next.own.iter().any(|k| k.code == target && k.discipline == d) {
        let Some(lib) = library else { return Err(format!("no {} code `{target}`", d.key())) };
        let mut copy = lib.clone();
        copy.default = false;
        copy.superseded_by.clear();
        copy.based_on = lib.code.clone();
        next.own.push(copy);
    }
    let i = next.own.iter().position(|k| k.code == target && k.discipline == d).ok_or_else(|| format!("no code `{target}`"))?;
    match reset {
        Some(None) => {
            if library.is_some() {
                next.own.remove(i);
            } else {
                let own = &mut next.own[i];
                own.sections.clear();
                own.sources.clear();
                own.kinds.clear();
            }
            return Ok(());
        }
        Some(Some(key)) => {
            let own = &mut next.own[i];
            let of = |at: &String| at == &key || at.starts_with(&format!("{key}."));
            own.sources.retain(|at, _| !of(at));
            own.kinds.retain(|at, _| !of(at));
            own.sections.remove(&key);
            if let Some(lib) = library
                && let Some(v) = lib.sections.get(&key)
            {
                own.sections.insert(key.clone(), v.clone());
                own.sources.extend(lib.sources.iter().filter(|(at, _)| of(at)).map(|(k, v)| (k.clone(), v.clone())));
                own.kinds.extend(lib.kinds.iter().filter(|(at, _)| of(at)).map(|(k, v)| (k.clone(), *v)));
            }
            return Ok(());
        }
        None => {}
    }
    let mut ordinary = BTreeSet::new();
    for (key, rules) in patches {
        // A section asked with no rule changes nothing, and is not checked.
        let asked_none = rules.is_empty();
        let resolved = resolve_in(next, d, &key);
        // A utility's or a country's method is the amendment's own whole, whatever another's over it holds.
        let known = if super::is_whole(d, &key) {
            super::whole_section(&next.own[i], &key).unwrap_or_else(|| resolved.value.clone())
        } else {
            resolved.value.clone()
        };
        let def = section_def(d, &key);
        // The electrical settings are entries by name: a new one is added, and one a code under it names is taken away as null.
        let settings = d == Discipline::Electrical && crate::electrical::SECTIONS.contains(&key.as_str());
        let reference = def.is_some_and(|def| def.read_by.is_empty()) || settings;
        let mut section = next.own[i].sections.get(&key).and_then(Value::as_object).cloned().unwrap_or_default();
        let mut set = Vec::new();
        for (k, v) in rules {
            if !known.contains_key(&k) && !reference && !v.is_null() {
                let names: Vec<&str> = known.keys().map(String::as_str).collect();
                return Err(format!("`{k}` is no rule of {key}; they are {}", names.join(", ")));
            }
            if k.chars().count() > 128 {
                return Err("a rule's name is 128 characters at most".into());
            }
            // A setting taken away that a code under it names, or that a new project has, is null here, so it stays away;
            // the project's own change of it goes with it. A code under it names it whether or not this one gives it too:
            // the layers under this amendment alone, without it and those over it.
            let under = settings && v.is_null() && {
                let mut below = next.clone();
                let target = below.own[i].code.clone();
                // The layers as they stand, not in the order chosen: one made over this amendment, chosen before it,
                // stands under it all the same.
                let standing: Vec<String> = below.layers(d).iter().skip(1).map(|c| c.code.clone()).collect();
                if let Some(at) = standing.iter().position(|a| *a == target) {
                    let under = standing[..at].to_vec();
                    below.choice_mut(d).amendments = under.clone();
                    // Each stands where it stood, though what it was made over may now be left out of the list.
                    let base = below.base(d).code.clone();
                    for c in below.own.iter_mut().filter(|c| c.discipline == d && under.contains(&c.code)) {
                        c.amends = base.clone();
                    }
                } else if let Some(o) = below.own[i].sections.get_mut(&key).and_then(Value::as_object_mut) {
                    o.remove(&k);
                }
                layered(&below, d, &key).value.get(&k).is_some_and(|v| !v.is_null())
            };
            if v.is_null()
                && settings
                && (under || crate::electrical::starter_has(&key, &k) || resolved.from.get(&k) == Some(&Layer::Project))
            {
                section.insert(k.clone(), Value::Null);
                if let Some(changes) = next.choice_mut(d).changes.get_mut(&key) {
                    changes.remove(&k);
                }
            } else if v.is_null() {
                section.remove(&k);
            } else {
                section.insert(k.clone(), v);
                set.push(k);
            }
        }
        // As the section types its rules, so `1100` is the `1100.0` the code has.
        if let Some(def) = def {
            let mut all = known.clone();
            all.extend(section.clone());
            if let Ok(Value::Object(canon)) = (def.read)(&Value::Object(all)) {
                for (k, v) in section.iter_mut() {
                    if let Some(x) = canon.get(k) {
                        *v = x.clone();
                    }
                }
            }
        }
        let own = &mut next.own[i];
        // A number of BIMCraft's copy that is changed is no longer its document's: said so where it is.
        for k in &set {
            let at = format!("{key}.{k}");
            if library.is_some_and(|lib| lib.section(&key).and_then(|o| o.get(k)) != section.get(k)) {
                own.sources.insert(at.clone(), Source::Text(format!("{target}: changed in this project")));
                own.kinds.insert(at, Kind::Assumption);
            }
        }
        let gone: Vec<String> = own
            .sources
            .keys()
            .filter(|at| at.split_once('.').is_some_and(|(s, r)| s == key && !section.contains_key(r)))
            .cloned()
            .collect();
        for at in gone {
            own.sources.remove(&at);
            own.kinds.remove(&at);
        }
        if section.is_empty() {
            own.sections.remove(&key);
        } else {
            own.sections.insert(key.clone(), Value::Object(section));
        }
        // A utility's or a country's method answers for its own utility wherever it lies, under another's too: the one
        // changed is checked whole on its layer, not only the one in force. Only here, as it is changed: a file that holds
        // one broken still opens, and takes other edits.
        if super::is_whole(d, &key)
            && let (Some(def), Some(whole)) = (def, super::whole_section(&next.own[i], &key))
        {
            def.check(&Value::Object(whole)).map_err(|e| format!("{} {key} of {target}: {e}", d.key()))?;
        } else if def.is_some() && !settings && !asked_none && !super::is_whole(d, &key) {
            ordinary.insert(key.clone());
        }
    }
    // An ordinary section changed is checked, once all its patches are in, as this layer and the ones under it make it,
    // not only as it is in force, where a layer over it may hide what it holds until that layer goes. The layers in the
    // order they stand (an amendment over another stands over it, whatever order the project chose them in).
    if !ordinary.is_empty() {
        let standing: Vec<String> = next.layers(d).iter().skip(1).map(|c| c.code.clone()).collect();
        let mut upto = next.clone();
        if let Some(at) = standing.iter().position(|a| a == target) {
            let under = &standing[..=at];
            upto.choice_mut(d).amendments = under.to_vec();
            // Each stands where it stood, though what it was made over may now be left out of the list.
            let base = upto.base(d).code.clone();
            for c in upto.own.iter_mut().filter(|c| c.discipline == d && under.contains(&c.code)) {
                c.amends = base.clone();
            }
        }
        for key in &ordinary {
            let Some(def) = section_def(d, key) else { continue };
            let made = super::layered(&upto, d, key).value;
            def.check(&Value::Object(made)).map_err(|e| format!("{} {key} of {target}: {e}", d.key()))?;
        }
    }
    Ok(())
}
