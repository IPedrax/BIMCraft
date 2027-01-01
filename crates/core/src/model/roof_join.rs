//! A roof may run into another roof that has a host of its own. The geometry, the tools and the caches
//! all follow the same path, even while an edit or a file is still being checked.

use super::{Element, Guid, Model, Roof, Slope};
use std::collections::BTreeSet;

impl Model {
    /// From the immediate host to the last roof. Files and edits can reach the geometry code before validation.
    pub(crate) fn roof_hosts(&self, mut join: Option<Guid>) -> Result<Vec<(Guid, &Roof)>, String> {
        let mut hosts = Vec::new();
        let mut seen = BTreeSet::new();
        while let Some(g) = join {
            if !seen.insert(g) {
                return Err(format!("the roof joins form a cycle through roof {}", self.shown(g)));
            }
            let Some(Element::Roof(host)) = self.elements.get(g) else {
                return Err(format!("it joins element {g}, which isn't a roof"));
            };
            hosts.push((g, host));
            join = host.join;
        }
        Ok(hosts)
    }

    /// Whether the proposed join has a valid path that doesn't lead back to the roof being edited.
    pub(crate) fn roof_join_acyclic(&self, roof: Guid, host: Guid) -> bool {
        self.roof_hosts(Some(host)).is_ok_and(|hosts| hosts.iter().all(|(g, _)| *g != roof))
    }

    pub(super) fn roof_faces_indexed(&self, r: &Roof) -> Result<Vec<(Option<usize>, Slope)>, String> {
        // Work back from the last host, using the slopes left after each join. No recursion, even for a long chain.
        let mut hosts = self.roof_hosts(r.join)?;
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

    #[test]
    fn following_a_long_chain_stops_at_the_first_repeated_roof_even_before_validation() {
        let mut s = Session::new();
        let bottom = s.execute("roof", &json!({"boundary":[[0,0],[4000,0],[4000,3000],[0,3000]],"slope":0})).unwrap();
        let m = s.model_mut();
        let first = m.guid(bottom["id"].as_u64().unwrap());
        let Some(Element::Roof(mut roof)) = m.elements.get(first).cloned() else { panic!() };
        let mut last = first;
        for _ in 0..128 {
            roof.join = Some(last);
            roof.offset += 500.;
            let id = m.insert(Element::Roof(roof.clone()));
            last = m.guid(id);
        }
        assert_eq!(m.roof_hosts(Some(last)).unwrap().len(), 129);
        assert!(!m.roof_join_acyclic(first, last));
        assert!(!m.roof_faces(&roof).unwrap().is_empty());
        let Some(Element::Roof(root)) = m.elements.get_mut(first) else { panic!() };
        root.join = Some(last);
        assert!(m.roof_faces(&roof).unwrap_err().contains("cycle"));
    }
}
