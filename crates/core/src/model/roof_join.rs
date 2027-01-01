//! A roof may run into another roof that has a host of its own. The geometry, the tools and the caches
//! all follow the same path, even while an edit or a file is still being checked.

use super::{Element, Guid, Model, Roof, RoofJoinRefusal, Slope};
use std::collections::BTreeSet;

// Validation rebuilds the cuts for each roof. Bound that work even for an unchecked file.
const MAX_ROOF_JOINS: usize = 32;

impl Model {
    /// From the immediate host to the last roof. Files and edits can reach the geometry code before validation.
    pub(crate) fn roof_hosts(&self, mut join: Option<Guid>) -> Result<Vec<(Guid, &Roof)>, (RoofJoinRefusal, String)> {
        let mut hosts = Vec::new();
        let mut seen = BTreeSet::new();
        while let Some(g) = join {
            if !seen.insert(g) {
                return Err((RoofJoinRefusal::Cycle, format!("the roof joins form a cycle through roof {}", self.shown(g))));
            }
            if hosts.len() == MAX_ROOF_JOINS {
                return Err((RoofJoinRefusal::TooLong, format!("a chain can have at most {MAX_ROOF_JOINS} roof joins")));
            }
            let Some(Element::Roof(host)) = self.elements.get(g) else {
                return Err((RoofJoinRefusal::NotARoof, format!("it joins element {g}, which isn't a roof")));
            };
            hosts.push((g, host));
            join = host.join;
        }
        Ok(hosts)
    }

    /// What would prevent adding this join, apart from the two roofs' positions.
    pub(crate) fn roof_host_refusal(&self, roof: Guid, host: Guid) -> Option<RoofJoinRefusal> {
        match self.roof_hosts(Some(host)) {
            Err((why, _)) => Some(why),
            Ok(hosts) => hosts.iter().any(|(g, _)| *g == roof).then_some(RoofJoinRefusal::Cycle),
        }
    }

    pub(super) fn roof_faces_indexed(&self, r: &Roof) -> Result<Vec<(Option<usize>, Slope)>, String> {
        // Work back from the last host, using the slopes left after each join. No recursion, even for a long chain.
        let mut hosts = self.roof_hosts(r.join).map_err(|(_, message)| message)?;
        let Some((_, mut host)) = hosts.pop() else { return self.unjoined_roof_faces(r) };
        let mut faces = self.unjoined_roof_faces(host)?;
        for child in hosts.into_iter().rev().map(|(_, h)| h).chain([r]) {
            faces = self.trim_roof_faces(child, host, faces)?;
            host = child;
        }
        Ok(faces)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Session;
    use serde_json::json;

    fn roofs(joins: usize) -> (Session, Guid, Guid) {
        let mut s = Session::new();
        let bottom = s.execute("roof", &json!({"boundary":[[0,0],[4000,0],[4000,3000],[0,3000]],"slope":0})).unwrap();
        let m = s.model_mut();
        let first = m.guid(bottom["id"].as_u64().unwrap());
        let Some(Element::Roof(mut roof)) = m.elements.get(first).cloned() else { panic!() };
        let mut last = first;
        for _ in 0..joins {
            roof.join = Some(last);
            roof.offset += 500.;
            let id = m.insert(Element::Roof(roof.clone()));
            last = m.guid(id);
        }
        (s, first, last)
    }

    #[test]
    fn a_repeated_roof_is_a_cycle_even_before_validation() {
        let (mut s, first, last) = roofs(2);
        let m = s.model_mut();
        assert_eq!(m.roof_host_refusal(first, last), Some(RoofJoinRefusal::Cycle));
        let Some(Element::Roof(root)) = m.elements.get_mut(first) else { panic!() };
        root.join = Some(last);
        let Some(Element::Roof(roof)) = m.elements.get(last) else { panic!() };
        assert!(m.roof_faces(roof).unwrap_err().contains("cycle"));
        assert!(m.check().unwrap_err().contains("cycle"));
    }

    #[test]
    fn a_chain_at_the_limit_opens_but_one_more_join_is_refused_before_cutting() {
        let (mut s, _, last) = roofs(MAX_ROOF_JOINS);
        let m = s.model_mut();
        let Some(Element::Roof(mut roof)) = m.elements.get(last).cloned() else { panic!() };
        assert_eq!(m.roof_hosts(roof.join).unwrap().len(), MAX_ROOF_JOINS);
        assert!(!m.roof_faces(&roof).unwrap().is_empty());
        m.check().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("chain.bimc");
        let text = m.to_json().unwrap();
        let saved: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(saved["format"], crate::model::FORMAT);
        std::fs::write(&path, text).unwrap();
        let mut back = Session::new();
        back.execute("open", &json!({"path":path})).unwrap();
        let Some(Element::Roof(top)) = back.model.elements.get(last) else { panic!() };
        assert_eq!(back.model.roof_hosts(top.join).unwrap().len(), MAX_ROOF_JOINS);

        // Bypass the command, as when reading an invalid project.
        roof.offset += 500.;
        roof.join = Some(last);
        let id = m.insert(Element::Roof(roof.clone()));
        assert_eq!(m.roof_join_refusal(id, m.elements.id(last).unwrap()), Some(RoofJoinRefusal::TooLong));
        let error = m.roof_faces(&roof).unwrap_err();
        assert!(error.contains("32") && error.contains("joins"), "{error}");
        assert!(m.check().unwrap_err().contains(&error));
        let invalid = dir.path().join("too-long.bimc");
        std::fs::write(&invalid, m.to_json().unwrap()).unwrap();
        let message = back.execute("open", &json!({"path":invalid})).unwrap_err();
        assert!(message.contains(&error), "{message}");
    }
}
