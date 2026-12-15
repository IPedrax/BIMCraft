//! A central snapshot uses the ordinary project container and is checked once when loaded.

use std::borrow::Cow;

use crate::bimc;
use crate::memory::{self, Budget};
use crate::model::Model;

/// Bound both the file and its expanded project, even in a process without a memory meter.
pub(super) const LIMIT: u64 = 1 << 30;

pub(super) fn encode(model: &Model) -> Result<Vec<u8>, String> {
    if !model.loaded.is_empty() {
        return Err("unload linked projects before creating a central folder".into());
    }
    if model.format != crate::model::FORMAT {
        return Err("the project must use the current central folder format".into());
    }
    let text = model.to_json()?;
    within_limit(text.len() as u64)?;
    let bytes = bimc::pack(&text, 6)?;
    within_limit(bytes.len() as u64)?;
    Ok(bytes)
}

pub(super) fn decode(bytes: &[u8]) -> Result<Model, String> {
    let packed = bytes.len() as u64;
    within_limit(packed)?;
    let zipped = bimc::is_zip(bytes);
    let size = if zipped { bimc::inflated_size(bytes).ok_or("the snapshot archive has no readable project")? } else { packed };
    within_limit(size)?;
    let budget = Budget::start(size.max(packed), memory::PROJECT)?.unwrap_or_else(Budget::none);
    let text = if zipped {
        Cow::Owned(bimc::unpack(bytes.to_vec(), size)?)
    } else {
        Cow::Borrowed(std::str::from_utf8(bytes).map_err(|e| format!("the snapshot isn't text: {e}"))?)
    };
    budget.check()?;
    let (mut model, left_out) = Model::read_parts(&text, &budget)?.ok_or("the snapshot isn't a complete current project")?;
    if model.format != crate::model::FORMAT {
        return Err("the snapshot does not match the central folder format".into());
    }
    drop(text);
    if !left_out.is_empty() {
        return Err(format!("the snapshot holds {} fields or elements this build can't read", left_out.len()));
    }
    model.names_from_file();
    budget.check()?;
    model.check()?;
    Ok(model)
}

fn within_limit(size: u64) -> Result<(), String> {
    if size > LIMIT { Err(format!("the snapshot is {size} bytes, over the {LIMIT}-byte limit")) } else { Ok(()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Session;
    use serde_json::json;

    #[test]
    fn snapshot_round_trips_as_an_ordinary_project_file() {
        let mut session = Session::new();
        session.execute("wall", &json!({"points": [[0, 0], [3500, 0]]})).unwrap();
        let expected = session.model.to_json().unwrap();
        let snapshot = encode(&session.model).unwrap();
        assert!(bimc::is_zip(&snapshot));
        assert_eq!(bimc::unpack(snapshot.clone(), LIMIT).unwrap(), expected);
        assert_eq!(decode(&snapshot).unwrap().to_json().unwrap(), expected);
        assert_eq!(decode(expected.as_bytes()).unwrap().to_json().unwrap(), expected);
    }

    #[test]
    fn snapshot_preserves_zero_density_and_refuses_unrecorded_link_contents() {
        let mut session = Session::new();
        session.execute("material", &json!({"name":"Concrete", "density":0, "mass_per_m2":0})).unwrap();
        let recovered = decode(&encode(&session.model).unwrap()).unwrap();
        assert_eq!(recovered, *session.model);
        let mut with_links = recovered;
        with_links.loaded.insert("other.bimc".into(), session.model.clone());
        assert!(encode(&with_links).is_err());
    }

    #[test]
    fn snapshot_refuses_truncation_and_an_oversized_expanded_project() {
        let mut snapshot = bimc::pack("{}", 6).unwrap();
        assert!(decode(&snapshot[..snapshot.len() / 2]).is_err());

        let directory = snapshot.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
        snapshot[directory + 24..directory + 28].copy_from_slice(&((LIMIT + 1) as u32).to_le_bytes());
        assert!(decode(&snapshot).err().unwrap().contains("limit"));
    }

    #[test]
    fn snapshot_refuses_a_model_with_unknown_fields_or_invalid_settings() {
        let session = Session::new();
        let mut project: serde_json::Value = serde_json::from_str(&session.model.to_json().unwrap()).unwrap();
        project["future_setting"] = json!(true);
        let invalid = bimc::pack(&project.to_string(), 6).unwrap();
        assert!(decode(&invalid).err().unwrap().contains("can't read"));

        project.as_object_mut().unwrap().remove("future_setting");
        project["halftone"] = json!(0);
        let invalid = bimc::pack(&project.to_string(), 6).unwrap();
        assert!(decode(&invalid).err().unwrap().contains("halftone"));
    }
}
